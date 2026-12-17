use super::{Service, agent_call, agent_failure, fail, tool_error, tools, validate_args};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread;

const LATEST_LEGACY: &str = "2025-11-25";
const LEGACY_VERSIONS: &[&str] = &[LATEST_LEGACY, "2025-06-18", "2025-03-26", "2024-11-05"];
const MODERN_VERSION: &str = "2026-07-28";
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const CLIENT_INFO_KEY: &str = "io.modelcontextprotocol/clientInfo";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";
const MAX_FRAME_BYTES: u64 = 1024 * 1024;
const MAX_PENDING_CALLS: usize = 8;

type PendingCalls = Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>;
type Output = Arc<Mutex<io::Stdout>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Era {
    Legacy(Option<&'static str>),
    Modern,
}

impl Era {
    fn old_tool_schema(self) -> bool {
        matches!(self, Self::Legacy(Some("2024-11-05" | "2025-03-26")))
    }
}

fn response(id: &Value, era: Era, mut result: Value) -> Value {
    if era == Era::Modern {
        result["resultType"] = json!("complete");
        result["_meta"][SERVER_INFO_KEY] = server_info();
    }
    if era.old_tool_schema()
        && let Some(payload) = result.as_object_mut()
    {
        payload.remove("structuredContent");
    }
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: &Value, code: i32, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

fn server_info() -> Value {
    json!({"name": env!("CARGO_PKG_NAME"), "version": env!("CARGO_PKG_VERSION")})
}

fn cache_hints(result: &mut Value) {
    result["ttlMs"] = json!(0);
    result["cacheScope"] = json!("private");
}

fn request_id(value: &Value) -> bool {
    value.is_string() || value.is_i64() || value.is_u64()
}

fn request_era(
    request: &Value,
    id: &Value,
    legacy_version: Option<&'static str>,
) -> std::result::Result<Era, Value> {
    let params = &request["params"];
    let method = request["method"].as_str().unwrap_or_default();
    let meta = params.get("_meta");
    if meta.is_some_and(|value| !value.is_object()) {
        return Err(error(id, -32602, "Invalid params: _meta must be an object"));
    }
    match meta.and_then(|value| value.get(VERSION_KEY).map(|version| (value, version))) {
        Some((meta, version)) if version == MODERN_VERSION => {
            if !meta[CLIENT_CAPABILITIES_KEY].is_object() {
                return Err(error(
                    id,
                    -32602,
                    "Invalid params: clientCapabilities must be an object",
                ));
            }
            if meta
                .get(CLIENT_INFO_KEY)
                .is_some_and(|info| !info["name"].is_string() || !info["version"].is_string())
            {
                return Err(error(
                    id,
                    -32602,
                    "Invalid params: clientInfo must contain a name and version",
                ));
            }
            Ok(Era::Modern)
        }
        Some((_, version)) if version.is_string() => {
            let supported = std::iter::once(MODERN_VERSION)
                .chain(LEGACY_VERSIONS.iter().copied())
                .collect::<Vec<_>>();
            let mut reply = error(id, -32022, "Unsupported protocol version");
            reply["error"]["data"] = json!({"supported": supported, "requested": version});
            Err(reply)
        }
        Some(_) => Err(error(
            id,
            -32602,
            "Invalid params: protocol version must be a string",
        )),
        None if method == "server/discover" => Err(error(
            id,
            -32602,
            "Invalid params: protocol version is required",
        )),
        None => Ok(Era::Legacy(legacy_version)),
    }
}

fn tool_catalog(era: Era) -> Value {
    let mut catalog = tools();
    for tool in catalog.as_array_mut().into_iter().flatten() {
        let Some(tool) = tool.as_object_mut() else {
            continue;
        };
        if era.old_tool_schema() {
            tool.remove("outputSchema");
            tool.remove("title");
        }
        if era == Era::Legacy(Some("2024-11-05")) {
            tool.remove("annotations");
        }
        // Task execution hints are specific to the 2025-11-25 revision.
        if era != Era::Legacy(Some(LATEST_LEGACY)) {
            tool.remove("execution");
        }
    }
    catalog
}

fn handle_request(
    id: &Value,
    era: Era,
    request: &Value,
    legacy_version: &mut Option<&'static str>,
) -> Value {
    let method = request["method"].as_str().unwrap_or_default();
    match (era, method) {
        (Era::Legacy(_), "initialize") => {
            let Some(requested) = request["params"]["protocolVersion"].as_str() else {
                return error(id, -32602, "Invalid params: protocolVersion is required");
            };
            if legacy_version.is_some() {
                return error(id, -32600, "The legacy session is already initialized");
            }
            let version = LEGACY_VERSIONS
                .iter()
                .copied()
                .find(|version| *version == requested)
                .unwrap_or(LATEST_LEGACY);
            *legacy_version = Some(version);
            response(
                id,
                era,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": server_info(),
                }),
            )
        }
        (Era::Legacy(_), "ping") => response(id, era, json!({})),
        (Era::Modern, "server/discover") => {
            let mut result = json!({
                "supportedVersions": [MODERN_VERSION],
                "capabilities": {"tools": {}},
            });
            cache_hints(&mut result);
            response(id, era, result)
        }
        (_, "tools/list") => {
            if era == Era::Legacy(None) {
                return error(id, -32002, "Send initialize before using legacy tools");
            }
            if request["params"].get("cursor").is_some() {
                return error(
                    id,
                    -32602,
                    "Invalid params: the tool catalog fits on one page",
                );
            }
            let mut result = json!({"tools": tool_catalog(era)});
            if era == Era::Modern {
                cache_hints(&mut result);
            }
            response(id, era, result)
        }
        _ => error(id, -32601, "Method not found"),
    }
}

fn write_frame(output: &Output, value: &Value) -> io::Result<()> {
    let mut out = output.lock().unwrap();
    writeln!(out, "{value}")?;
    out.flush()
}

fn dispatch_call(
    service: &Service,
    output: &Output,
    pending: &PendingCalls,
    id: Value,
    era: Era,
    request: &Value,
) -> Result<()> {
    let Some(name) = request["params"]["name"].as_str() else {
        return Ok(write_frame(
            output,
            &error(&id, -32602, "Invalid params: tool name is required"),
        )?);
    };
    let args = request["params"]
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !args.is_object() {
        write_frame(
            output,
            &error(
                &id,
                -32602,
                "Invalid params: tool arguments must be an object",
            ),
        )?;
        return Ok(());
    }
    if let Err(err) = validate_args(name, &args) {
        let known_tool = super::tool_descriptors()
            .iter()
            .any(|tool| tool["name"] == name);
        let reply = if agent_call(name, &args) {
            response(
                &id,
                era,
                super::failure(crate::errors::agent_error("invalid-arguments")),
            )
        } else if era == Era::Modern && known_tool {
            response(&id, era, fail("invalid-arguments", err.to_string(), None))
        } else {
            error(&id, -32602, err.to_string())
        };
        write_frame(output, &reply)?;
        return Ok(());
    }
    let key = id.to_string();
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut calls = pending.lock().unwrap();
        if calls.contains_key(&key) {
            drop(calls);
            return Ok(write_frame(
                output,
                &error(
                    &Value::Null,
                    -32600,
                    "Invalid Request: duplicate request id",
                ),
            )?);
        }
        if calls.len() >= MAX_PENDING_CALLS {
            drop(calls);
            return Ok(write_frame(
                output,
                &error(&id, -32000, "Too many in-flight tool calls"),
            )?);
        }
        calls.insert(key.clone(), Arc::clone(&cancelled));
    }

    let caller = service.clone();
    let writer = Arc::clone(output);
    let calls = Arc::clone(pending);
    let name = name.to_owned();
    let worker_id = id.clone();
    let worker_key = key.clone();
    let worker = thread::Builder::new().spawn(move || {
        let result = if cancelled.load(Ordering::SeqCst) || caller.shutdown.load(Ordering::SeqCst) {
            None
        } else {
            Some(
                caller
                    .call(&name, &args)
                    .unwrap_or_else(|err| tool_error(&err)),
            )
        };
        if let Some(result) = result {
            let result = if agent_call(&name, &args) {
                agent_failure(result)
            } else {
                result
            };
            let reply = response(&worker_id, era, result);
            let mut out = writer.lock().unwrap();
            if !cancelled.load(Ordering::SeqCst) && !caller.shutdown.load(Ordering::SeqCst) {
                let _ = writeln!(out, "{reply}").and_then(|()| out.flush());
            }
        }
        calls.lock().unwrap().remove(&worker_key);
    });
    if worker.is_err() {
        pending.lock().unwrap().remove(&key);
        write_frame(output, &error(&id, -32603, "Unable to start tool call"))?;
    }
    Ok(())
}

fn read_frames(service: &Service, input: &mut impl BufRead, output: &Output) -> Result<()> {
    let pending = PendingCalls::default();
    let mut legacy_version = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = input
            .take(MAX_FRAME_BYTES + 1)
            .read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(());
        }
        if read as u64 > MAX_FRAME_BYTES {
            bail!("MCP message exceeds 1 MiB");
        }
        let request: Value = match serde_json::from_slice(&line) {
            Ok(request) => request,
            Err(_) => {
                write_frame(output, &error(&Value::Null, -32700, "Parse error"))?;
                continue;
            }
        };
        let id = request.get("id");
        let method = request["method"].as_str();
        if request["jsonrpc"] != "2.0" || method.is_none() || id.is_some_and(|id| !request_id(id)) {
            write_frame(output, &error(&Value::Null, -32600, "Invalid Request"))?;
            continue;
        }
        let method = method.unwrap();
        if request
            .get("params")
            .is_some_and(|params| !params.is_object())
        {
            if let Some(id) = id {
                write_frame(
                    output,
                    &error(id, -32602, "Invalid params: expected an object"),
                )?;
            }
            continue;
        }
        let Some(id) = id else {
            if method == "notifications/cancelled" {
                let target = &request["params"]["requestId"];
                if request_id(target)
                    && let Some(cancelled) = pending.lock().unwrap().get(&target.to_string())
                {
                    cancelled.store(true, Ordering::SeqCst);
                }
            }
            continue;
        };
        let era = match request_era(&request, id, legacy_version) {
            Ok(era) => era,
            Err(reply) => {
                write_frame(output, &reply)?;
                continue;
            }
        };
        if method == "tools/call" {
            if era == Era::Legacy(None) {
                write_frame(
                    output,
                    &error(id, -32002, "Send initialize before using legacy tools"),
                )?;
            } else {
                dispatch_call(service, output, &pending, id.clone(), era, &request)?;
            }
        } else {
            write_frame(
                output,
                &handle_request(id, era, &request, &mut legacy_version),
            )?;
        }
    }
}

fn cancel_and_wait(service: &Service) {
    service.shutdown.store(true, Ordering::SeqCst);
    service.cancel_and_wait(None);
}

#[cfg(unix)]
struct Signals {
    handle: signal_hook::iterator::Handle,
    worker: Option<thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl Signals {
    fn new(service: Service) -> io::Result<Self> {
        let mut signals = signal_hook::iterator::Signals::new([
            signal_hook::consts::SIGINT,
            signal_hook::consts::SIGTERM,
        ])?;
        let handle = signals.handle();
        let worker = thread::Builder::new().spawn(move || {
            if signals.forever().next().is_some() {
                cancel_and_wait(&service);
                std::process::exit(130);
            }
        })?;
        Ok(Self {
            handle,
            worker: Some(worker),
        })
    }
}

#[cfg(unix)]
impl Drop for Signals {
    fn drop(&mut self) {
        self.handle.close();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(super) fn serve(service: Service) -> Result<()> {
    // EOF is the portable shutdown signal. Unix also supports process signals.
    #[cfg(unix)]
    let _signals = Signals::new(service.clone())?;
    eprintln!(
        "sonjoo MCP server ready (network: {})",
        if service.options.allow_private {
            "private destinations allowed"
        } else {
            "public destinations only"
        }
    );
    let result = read_frames(
        &service,
        &mut io::stdin().lock(),
        &Arc::new(Mutex::new(io::stdout())),
    );
    cancel_and_wait(&service);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modern_catalog_and_discovery_use_current_envelopes() {
        let id = json!("probe");
        let mut legacy_version = None;
        for method in ["server/discover", "tools/list"] {
            let request = json!({"method": method, "params": {"_meta": {
                VERSION_KEY: MODERN_VERSION,
                CLIENT_CAPABILITIES_KEY: {},
            }}});
            let reply = handle_request(
                &id,
                request_era(&request, &id, legacy_version).unwrap(),
                &request,
                &mut legacy_version,
            );
            let result = &reply["result"];
            assert_eq!(reply["id"], id);
            assert_eq!(result["resultType"], "complete");
            assert_eq!(result["_meta"][SERVER_INFO_KEY]["name"], "sonjoo");
            assert_eq!(result["ttlMs"], 0);
            assert_eq!(result["cacheScope"], "private");
            if method == "server/discover" {
                assert_eq!(result["supportedVersions"], json!([MODERN_VERSION]));
                assert_eq!(result["capabilities"]["tools"], json!({}));
            } else {
                assert!(
                    result["tools"]
                        .as_array()
                        .is_some_and(|tools| !tools.is_empty())
                );
            }
        }
        assert!(legacy_version.is_none());
    }

    #[test]
    fn tools_list_returns_explicit_annotations() {
        let expected = [
            // Starting a run also discards any previously retained unsaved report.
            ("audit_url", false, true, false, true),
            ("audit_config", true, false, true, false),
            ("manage_profile", false, true, false, false),
            ("manage_schedule", false, true, false, false),
            ("log_import", false, true, false, false),
            ("log_crawlers", true, false, true, true),
            ("log_coverage", true, false, true, false),
            ("cancel_run", false, true, true, false),
            ("audit_status", true, false, true, false),
            ("list_audits", true, false, true, false),
            ("get_audit", true, false, true, false),
            ("get_findings", true, false, true, false),
            ("get_rule_pages", true, false, true, false),
            ("compare_audits", true, false, true, false),
            ("list_rules", true, false, true, false),
            ("explain_rule", true, false, true, false),
        ];

        for era in [
            Era::Modern,
            Era::Legacy(Some(LATEST_LEGACY)),
            Era::Legacy(Some("2025-06-18")),
            Era::Legacy(Some("2025-03-26")),
        ] {
            let reply = handle_request(&json!(1), era, &json!({"method": "tools/list"}), &mut None);
            let tools = reply["result"]["tools"].as_array().unwrap();
            assert_eq!(tools.len(), expected.len());
            for (name, read_only, destructive, idempotent, open_world) in expected {
                let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
                assert_eq!(
                    tool["annotations"],
                    json!({
                        "readOnlyHint": read_only,
                        "destructiveHint": destructive,
                        "idempotentHint": idempotent,
                        "openWorldHint": open_world,
                    }),
                    "unexpected annotations for {name}"
                );
            }
        }
    }

    #[test]
    fn modern_requests_with_unsupported_versions_return_supported_versions() {
        let id = json!(1);
        let request =
            json!({"method": "server/discover", "params": {"_meta": {VERSION_KEY: "2099-01-01"}}});
        let error = request_era(&request, &id, None).err().unwrap();
        assert_eq!(error["error"]["code"], -32022);
        assert_eq!(error["error"]["data"]["requested"], "2099-01-01");
        assert_eq!(error["error"]["data"]["supported"][0], MODERN_VERSION);
    }

    #[test]
    fn modern_requests_require_client_capabilities() {
        let id = json!(1);
        let request = json!({"method": "tools/list", "params": {"_meta": {
            VERSION_KEY: MODERN_VERSION,
        }}});
        let error = request_era(&request, &id, None).err().unwrap();
        assert_eq!(error["error"]["code"], -32602);
    }

    #[test]
    fn legacy_requests_negotiate_without_modern_fields() {
        let id = json!(1);
        let mut legacy_version = None;
        let reply = handle_request(
            &id,
            Era::Legacy(None),
            &json!({"method": "initialize", "params": {"protocolVersion": "2025-11-25"}}),
            &mut legacy_version,
        );
        assert_eq!(legacy_version, Some(LATEST_LEGACY));
        assert_eq!(reply["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(reply["result"]["serverInfo"]["name"], "sonjoo");
        let list = handle_request(
            &id,
            Era::Legacy(legacy_version),
            &json!({"method": "tools/list"}),
            &mut legacy_version,
        );
        assert!(list["result"]["tools"].as_array().is_some());
        assert!(list["result"].get("resultType").is_none());
        assert!(list["result"].get("ttlMs").is_none());
    }

    #[test]
    fn older_legacy_clients_receive_text_without_new_tool_fields() {
        let old = Era::Legacy(Some("2024-11-05"));
        let reply = response(
            &json!("tool"),
            old,
            json!({
                "content": [{"type": "text", "text": "{}"}],
                "structuredContent": {},
            }),
        );
        assert!(reply["result"]["content"].is_array());
        assert!(reply["result"].get("structuredContent").is_none());
        for tool in tool_catalog(old).as_array().unwrap() {
            for field in ["outputSchema", "title", "annotations", "execution"] {
                assert!(tool.get(field).is_none(), "unexpected field: {field}");
            }
        }
    }
}
