//! Only a trusted, operator-supplied local AMP bundle is executable. Never run page JS.
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    io::{Read, Seek, Write},
    process::Command,
    time::{Duration, Instant},
};

const SCRIPT: &str = r#"
const fs = require('node:fs'), vm = require('node:vm');
const context = vm.createContext();
new vm.Script(fs.readFileSync(process.argv[1], 'utf8')).runInContext(context);
const validator = context.amp.validator;
(async () => {
    await validator.init();
    const result = validator.validateString(fs.readFileSync(0,'utf8'), 'AMP');
    const {status, validatorRevision, specFileRevision, errors} = result;
    process.stdout.write(JSON.stringify({
        status, validatorRevision, specFileRevision, totalDiagnostics: errors.length,
        diagnostics: errors.slice(0, 25).map(e => ({
            severity: e.severity, code: e.code, line: e.line, column: e.col,
            message: validator.renderErrorMessage(e).slice(0,512), specUrl: e.specUrl
        }))
    }));
})().catch(() => process.exit(1));
"#;

fn run(path: &std::path::Path, html: &str) -> Result<Value> {
    anyhow::ensure!(
        path.is_absolute() && html.len() <= 4 * 1024 * 1024,
        "Invalid bundle path or oversized input"
    );
    let mut input = tempfile::tempfile()?;
    input.write_all(html.as_bytes())?;
    input.rewind()?;
    let mut output = tempfile::tempfile()?;
    let mut child = Command::new("node")
        .args(["--max-old-space-size=128", "-e", SCRIPT])
        .arg(path)
        .env_remove("NODE_OPTIONS")
        .stdin(input)
        .stdout(output.try_clone()?)
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            anyhow::ensure!(status.success(), "Validator failed");
            break;
        }
        if start.elapsed() >= Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Validator timed out");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    output.rewind()?;
    Ok(serde_json::from_reader(output.take(128 * 1024))?)
}

pub(super) fn observe(url: &str, status: u16, html: &str) -> Option<Value> {
    let bundle = std::env::var_os("SONJOO_AMP_VALIDATOR")?;
    let mut result = match status {
        404 | 410 => json!({"status":"missing"}),
        200 if !html.is_empty() => {
            run(bundle.as_ref(), html).unwrap_or_else(|_| json!({"status":"validator-unavailable"}))
        }
        _ => json!({"status":"inaccessible"}),
    };
    result["url"] = json!(url);
    result["httpStatus"] = json!((status != 0).then_some(status));
    Some(result)
}

#[test]
#[ignore = "requires SONJOO_AMP_VALIDATOR pointing to the official validator_wasm.js and Node"]
fn official_diagnostics() {
    let url = "https://example.test/amp";
    let result = observe(url, 200, "<html amp><body>Invalid").unwrap();
    assert_eq!(result["status"], "FAIL");
    assert!(result["validatorRevision"].is_number() || result["validatorRevision"].is_string());
    assert_eq!(result["diagnostics"][0]["line"], 1);
    assert_eq!(observe(url, 404, "").unwrap()["status"], "missing");
    assert_eq!(observe(url, 403, "").unwrap()["status"], "inaccessible");
}
