use crate::model::{
    Case, Category, Contract, Input, Intent, IntentDecision, Kind, Mode, Status, Variant,
};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Value, json, value::RawValue};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
    fs::{self, File, OpenOptions},
    io::{BufWriter, Write},
    path::PathBuf,
    process::Command,
    sync::OnceLock,
};
use url::Url;

const VERSION: u32 = 1;
const INTENTS: [Intent; 5] = [
    Intent::Healthy,
    Intent::Defect,
    Intent::Boundary,
    Intent::NotApplicable,
    Intent::Unavailable,
];

pub struct Suite {
    pub categories: Vec<Category>,
    pub metadata: Value,
}

#[derive(Deserialize)]
struct SourceDeclarations {
    contracts: Vec<Box<RawValue>>,
    cases: Vec<Box<RawValue>>,
}

#[derive(Serialize)]
struct Inventory<'a> {
    metadata: &'a Value,
    registry: &'a [Value],
    contracts: Vec<Box<RawValue>>,
    cases: Vec<Box<RawValue>>,
}

pub fn inventory() -> Result<&'static Suite> {
    static SUITE: OnceLock<Result<Suite, String>> = OnceLock::new();
    SUITE
        .get_or_init(|| {
            load().map_err(|err| {
                let diagnostic = format!("{err:#}");
                if let Err(report_error) =
                    write_report("integrity-error", &json!({"error": diagnostic}))
                {
                    return format!("{diagnostic}; report write failed: {report_error:#}");
                }
                diagnostic
            })
        })
        .as_ref()
        .map_err(|err| anyhow!("{err}"))
}

pub fn fixtures_dir() -> PathBuf {
    // Cargo runs integration tests from the package root, even with a shared target directory.
    PathBuf::from("tests/fixtures/rule_validation")
}

pub fn asset_path(relative: &str) -> Result<PathBuf> {
    let base = fixtures_dir().join("sites").canonicalize()?;
    let path = base.join(relative).canonicalize()?;
    ensure!(
        path.starts_with(&base) && path.is_file(),
        "invalid fixture asset {relative:?}"
    );
    Ok(path)
}

pub fn input_for<'a>(case: &'a Case, category: &'a Category) -> Result<&'a Input> {
    match (&case.input, &case.fixture) {
        (Some(input), None) => Ok(input),
        (None, Some(name)) => category
            .fixtures
            .get(name)
            .with_context(|| format!("unknown fixture {name:?}")),
        _ => bail!("specify exactly one inline input or fixture name"),
    }
}

// Keep synthetic secrets and long size-boundary samples out of the source text.
fn expand_repeats(value: &mut String) -> Result<()> {
    const LIMIT: usize = 64 * 1024;
    let mut rest = value.as_str();
    let mut output = String::new();
    while let Some((prefix, tail)) = rest.split_once("{{repeat:") {
        let (spec, suffix) = tail.split_once("}}").context("unfinished fixture repeat")?;
        let (count, text) = spec.split_once(':').context("missing repeat text")?;
        let count = count.parse::<usize>()?;
        output.push_str(prefix);
        ensure!(
            count > 0
                && !text.is_empty()
                && text.len().saturating_mul(count) <= LIMIT.saturating_sub(output.len()),
            "invalid or oversized fixture repeat"
        );
        output.push_str(&text.repeat(count));
        rest = suffix;
    }
    if !output.is_empty() {
        ensure!(output.len() + rest.len() <= LIMIT, "oversized fixture text");
        output.push_str(rest);
        *value = output;
    }
    Ok(())
}

fn load() -> Result<Suite> {
    let registry = sonjoo::engine::registry();
    let mut registered = BTreeMap::new();
    for rule in &registry {
        let id = rule["id"].as_str().context("registry ID")?;
        ensure!(
            registered.insert(id, rule).is_none(),
            "duplicate registry rule {id}"
        );
    }
    let files = fs::read_dir(fixtures_dir())?.collect::<std::io::Result<Vec<_>>>()?;
    let mut paths = files
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .collect::<Vec<_>>();
    paths.sort();
    let mut categories = Vec::new();
    let mut source_contracts = Vec::new();
    let mut source_cases = Vec::new();
    let mut digest = Sha256::new();
    let mut unique_cases = HashSet::new();
    let mut assets = HashSet::new();
    for path in paths {
        let file = fs::read(&path)?;
        serde_json::from_slice::<UniqueJson>(&file)
            .with_context(|| format!("invalid JSON structure in {}", path.display()))?;
        let mut category: Category = serde_json::from_slice(&file)
            .with_context(|| format!("invalid fixture document {}", path.display()))?;
        for input in category.fixtures.values_mut().chain(
            category
                .cases
                .iter_mut()
                .filter_map(|case| case.input.as_mut()),
        ) {
            for value in input
                .html
                .iter_mut()
                .chain(&mut input.url)
                .chain(input.append_html.iter_mut().map(|append| &mut append.text))
            {
                expand_repeats(value)
                    .with_context(|| format!("invalid repeat in {}", path.display()))?;
            }
        }
        let name = path.file_stem().and_then(|name| name.to_str());
        ensure!(
            category.version == VERSION,
            "wrong fixture version in {}",
            path.display()
        );
        ensure!(
            name == Some(&category.category),
            "fixture category must match its filename"
        );
        ensure!(
            registry
                .iter()
                .any(|rule| rule["category"] == category.category),
            "unknown fixture category {}",
            category.category
        );
        digest.update(category.category.as_bytes());
        digest.update((file.len() as u64).to_le_bytes());
        digest.update(&file);
        let mut contracts = BTreeMap::new();
        for contract in &category.contracts {
            let id = &contract.rule_id;
            let rule = registered
                .get(id.as_str())
                .with_context(|| format!("unknown rule {id}"))?;
            ensure!(
                rule["category"] == category.category,
                "rule {id} in wrong category"
            );
            ensure!(
                contracts.insert(id, contract).is_none(),
                "duplicate contract for {id}"
            );
            validate_contract(contract).with_context(|| format!("contract {id}"))?;
        }
        for (name, input) in &category.fixtures {
            ensure!(identifier(name), "invalid fixture name {name:?}");
            let mode = if input.routes.is_empty() {
                Mode::Context
            } else {
                Mode::Http
            };
            validate_input(input, mode, &mut assets)
                .with_context(|| format!("fixture {}:{name}", category.category))?;
        }
        for case in &category.cases {
            ensure!(
                unique_cases.insert(case.case_id.clone()),
                "duplicate case ID {}",
                case.case_id
            );
            let contract = contracts.get(&case.rule_id).with_context(|| {
                format!(
                    "case {} missing local contract for {}",
                    case.case_id, case.rule_id
                )
            })?;
            let input = input_for(case, &category)?;
            validate_case(case, contract, input)
                .with_context(|| format!("case {}", case.case_id))?;
            validate_input(input, case.mode, &mut assets)
                .with_context(|| format!("case {} input", case.case_id))?;
        }
        validate_controls(&category)?;
        validate_reviewed_cases(&category)?;
        if std::env::var_os("SONJOO_VALIDATION_OUTPUT").is_some() {
            // Preserve numeric literals and other declarations for the independent artifact gate.
            let mut source: SourceDeclarations = serde_json::from_slice(&file)?;
            source_contracts.append(&mut source.contracts);
            source_cases.append(&mut source.cases);
        }
        categories.push(category);
    }
    let mut assets = assets.into_iter().collect::<Vec<_>>();
    assets.sort();
    for asset in assets {
        let bytes = fs::read(asset_path(&asset)?)?;
        digest.update(asset.as_bytes());
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    let mut binary = File::open(std::env::current_exe()?)?;
    let mut build_digest = digest_io::IoWrapper(Sha256::new());
    std::io::copy(&mut binary, &mut build_digest)?;
    let metadata = json!({
        "suite_version": VERSION,
        "fixture_version": VERSION,
        "commit_sha": command_version(Command::new("git").args(["rev-parse", "HEAD"]))?,
        "fixture_digest": hex::encode(digest.finalize()),
        "build_fingerprint": hex::encode(build_digest.0.finalize()),
        "run_id": hex::encode(rand::random::<[u8; 16]>()),
        "runtime": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "rustc": command_version(Command::new(option_env!("RUSTC").unwrap_or("rustc")).arg("--version"))?,
            "sonjoo": env!("CARGO_PKG_VERSION"),
        },
    });
    write_report(
        "inventory",
        &Inventory {
            metadata: &metadata,
            registry: &registry,
            contracts: source_contracts,
            cases: source_cases,
        },
    )?;
    Ok(Suite {
        categories,
        metadata,
    })
}

/// Serde rejects duplicate struct fields but normally lets maps replace earlier keys.
struct UniqueJson;

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Check;
        impl<'de> Visitor<'de> for Check {
            type Value = UniqueJson;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON value with unique object keys")
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(UniqueJson)
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(UniqueJson)
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(UniqueJson)
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(UniqueJson)
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(UniqueJson)
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(UniqueJson)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut values: A) -> Result<Self::Value, A::Error> {
                while values.next_element::<UniqueJson>()?.is_some() {}
                Ok(UniqueJson)
            }
            fn visit_map<A: MapAccess<'de>>(self, mut values: A) -> Result<Self::Value, A::Error> {
                let mut keys = HashSet::new();
                while let Some(key) = values.next_key::<String>()? {
                    if keys.contains(&key) {
                        return Err(de::Error::custom(format!("duplicate JSON key {key:?}")));
                    }
                    keys.insert(key);
                    values.next_value::<UniqueJson>()?;
                }
                Ok(UniqueJson)
            }
        }
        deserializer.deserialize_any(Check)
    }
}

pub fn command_version(command: &mut Command) -> Result<String> {
    let output = command
        .output()
        .with_context(|| format!("starting {command:?}"))?;
    ensure!(
        output.status.success(),
        "{command:?} returned {}",
        output.status
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

pub fn write_report(name: &str, report: &impl Serialize) -> Result<()> {
    let Some(directory) = std::env::var_os("SONJOO_VALIDATION_OUTPUT") else {
        return Ok(());
    };
    let directory = PathBuf::from(directory);
    fs::create_dir_all(&directory)?;
    let path = directory.join(format!("{name}.json"));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .with_context(|| {
            format!(
                "write {} (use a fresh SONJOO_VALIDATION_OUTPUT directory for every run)",
                path.display()
            )
        })?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer_pretty(&mut writer, report)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

fn specified(value: &str) -> bool {
    !value.trim().is_empty()
}

fn identifier(value: &str) -> bool {
    specified(value)
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'.' | b'_')
        })
}

fn validate_contract(contract: &Contract) -> Result<()> {
    for field in [
        &contract.behavior,
        &contract.page_types,
        &contract.prerequisites,
        &contract.evidence,
    ] {
        ensure!(specified(field), "empty contract field");
    }
    ensure!(!contract.kinds.is_empty(), "no contract kind");
    ensure!(
        !contract.sources.is_empty() || contract.policy.as_deref().is_some_and(specified),
        "give an independent source or explicit Sonjoo policy"
    );
    if contract
        .kinds
        .iter()
        .any(|kind| matches!(kind, Kind::Heuristic))
    {
        ensure!(
            contract.policy.as_deref().is_some_and(specified),
            "a heuristic requires explicit policy"
        );
    }
    for source in &contract.sources {
        let url = Url::parse(&source.url)?;
        ensure!(
            matches!(url.scheme(), "https" | "http"),
            "source must use HTTP(S)"
        );
        ensure!(specified(&source.section), "missing source section");
        jiff::civil::Date::strptime("%Y-%m-%d", &source.reviewed)?;
    }
    if let Some(review) = &contract.review {
        ensure!(
            specified(&review.reviewer) && specified(&review.note),
            "missing reviewer or review note"
        );
        jiff::civil::Date::strptime("%Y-%m-%d", &review.date)?;
        ensure!(
            review.content_digest.len() == 64
                && review
                    .content_digest
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
            "invalid review content digest"
        );
    }
    ensure!(
        !contract.required_modes.is_empty(),
        "no required execution mode"
    );
    ensure!(
        contract.required_modes.iter().collect::<HashSet<_>>().len()
            == contract.required_modes.len(),
        "repeat required mode"
    );
    ensure!(
        contract.known_gaps.iter().all(|gap| specified(gap)),
        "empty known gap"
    );
    for intent in INTENTS {
        match contract.intents.get(&intent) {
            Some(IntentDecision::Required { outcomes }) => ensure!(
                !outcomes.is_empty()
                    && outcomes.iter().collect::<HashSet<_>>().len() == outcomes.len(),
                "missing or duplicate outcomes for {intent:?}"
            ),
            Some(IntentDecision::Exempt { exemption }) => {
                ensure!(specified(exemption), "empty exemption for {intent:?}")
            }
            None => bail!("missing applicability decision for {intent:?}"),
        }
    }
    ensure!(
        contract
            .binary_defect_statuses
            .iter()
            .all(|status| matches!(status, Status::Warn | Status::Fail)),
        "binary defect labels must be warn or fail"
    );
    Ok(())
}

fn validate_case(case: &Case, contract: &Contract, input: &Input) -> Result<()> {
    ensure!(
        identifier(&case.case_id)
            && case
                .case_id
                .strip_prefix(&case.rule_id)
                .is_some_and(|suffix| suffix.starts_with('.') && suffix.len() > 1),
        "case ID must start with its rule ID and a dot"
    );
    ensure!(
        specified(&case.scenario) && specified(&case.prerequisites),
        "missing scenario or prerequisites"
    );
    let required = contract.intents.get(&case.intent);
    ensure!(
        matches!(required, Some(IntentDecision::Required { outcomes }) if outcomes.contains(&case.expected.status)),
        "expected status is not declared for this intent"
    );
    let reason = case.expected.reason.as_deref();
    ensure!(
        if case.expected.status == Status::NotMeasured {
            reason.is_some_and(specified) && reason != Some("unsupported")
        } else {
            reason.is_none()
        },
        "only not-measured cases specify a reason, and unsupported is never an expectation"
    );
    if let Some(control) = &case.control {
        ensure!(identifier(&control.group), "invalid negative control group");
    }
    ensure!(
        !case.expected.evidence.is_empty() || !case.expected.numeric_evidence.is_empty(),
        "a case must assert structured rule evidence"
    );
    for pointer in case
        .expected
        .evidence
        .keys()
        .chain(case.expected.numeric_evidence.keys())
        .chain(case.expected.report.keys())
    {
        ensure!(
            pointer.starts_with('/')
                && pointer
                    .split('~')
                    .skip(1)
                    .all(|suffix| suffix.starts_with(['0', '1'])),
            "invalid JSON pointer {pointer}"
        );
    }
    ensure!(
        case.expected
            .numeric_evidence
            .values()
            .all(|bounds| bounds.valid()),
        "invalid numeric evidence bounds"
    );
    ensure!(
        case.expected.requests.values().all(|bounds| bounds.valid()),
        "invalid request bounds"
    );
    ensure!(
        case.expected
            .message_contains
            .as_deref()
            .is_none_or(specified),
        "empty message assertion"
    );
    ensure!(
        case.config.is_null() || case.config.is_object(),
        "configuration must be an object"
    );
    ensure!(
        case.config.get("_runtime").is_none(),
        "fixtures cannot set internal runtime config"
    );
    ensure!(
        ["enable", "disable"]
            .iter()
            .all(|key| case.config["rules"].get(key).is_none()),
        "targeted rule selection is owned by the runner"
    );
    ensure!(
        case.mode == Mode::Context || !case.options.render_requested,
        "render_requested is only for a context case with explicit collection state"
    );
    ensure!(
        case.mode == Mode::Crawl || case.options.seed_routes.is_empty(),
        "seed routes require crawl mode"
    );
    ensure!(
        case.mode != Mode::Context || case.expected.requests.is_empty(),
        "context cases cannot assert network requests"
    );
    for route in case
        .options
        .seed_routes
        .iter()
        .chain(case.expected.requests.keys())
    {
        validate_route(route)?;
    }
    if case.mode != Mode::Context {
        ensure!(
            case.options
                .seed_routes
                .iter()
                .all(|route| input.routes.contains_key(route)),
            "seed route missing from fixture"
        );
    }
    Ok(())
}

fn validate_controls(category: &Category) -> Result<()> {
    let mut groups: BTreeMap<_, HashMap<Variant, (&Case, &Input)>> = BTreeMap::new();
    for case in &category.cases {
        if let Some(control) = &case.control {
            let previous = groups
                .entry((&case.rule_id, &control.group))
                .or_default()
                .insert(control.variant, (case, input_for(case, category)?));
            ensure!(
                previous.is_none(),
                "duplicate control variant for {}",
                case.case_id
            );
        }
    }
    for ((rule, group), states) in groups {
        let get = |variant| {
            states
                .get(&variant)
                .with_context(|| format!("control {rule}:{group} missing {variant:?}"))
        };
        let (baseline, baseline_input) = get(Variant::Baseline)?;
        let (mutated, mutated_input) = get(Variant::Mutated)?;
        let (restored, restored_input) = get(Variant::Restored)?;
        ensure!(
            baseline.intent == Intent::Healthy
                && mutated.intent == Intent::Defect
                && restored.intent == Intent::Healthy
                && baseline_input == restored_input
                && baseline_input != mutated_input
                && baseline.expected.status != mutated.expected.status
                && serde_json::to_value(&baseline.expected)?
                    == serde_json::to_value(&restored.expected)?
                && [mutated, restored]
                    .iter()
                    .all(|case| case.mode == baseline.mode
                        && case.options == baseline.options
                        && case.config == baseline.config),
            "control {rule}:{group} must change the input and independently restore the baseline"
        );
    }
    Ok(())
}

fn validate_reviewed_cases(category: &Category) -> Result<()> {
    for contract in &category.contracts {
        let Some(review) = &contract.review else {
            continue;
        };
        let approved = review
            .case_ids
            .iter()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        let declared = category
            .cases
            .iter()
            .filter(|case| case.rule_id == contract.rule_id)
            .map(|case| case.case_id.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        ensure!(
            !approved.is_empty() && approved.len() == review.case_ids.len(),
            "{} review has empty or duplicate case IDs",
            contract.rule_id
        );
        ensure!(
            approved == declared,
            "{} reviewed scenario list differs from fixture declarations (missing: {:?}; unreviewed: {:?})",
            contract.rule_id,
            approved.difference(&declared).collect::<Vec<_>>(),
            declared.difference(&approved).collect::<Vec<_>>()
        );
    }
    Ok(())
}

fn validate_route(route: &str) -> Result<()> {
    ensure!(
        route.starts_with('/')
            && !route.starts_with("//")
            && !route.contains(['\\', '#'])
            && !route
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace()),
        "fixture route must be an absolute local path: {route:?}"
    );
    Ok(())
}

fn validate_input(input: &Input, mode: Mode, assets: &mut HashSet<String>) -> Result<()> {
    if mode == Mode::Context {
        ensure!(
            !input.cookies_unavailable || input.cookies.is_none(),
            "cookies_unavailable cannot be combined with observed cookies"
        );
        ensure!(
            input.routes.is_empty()
                && input.www_routes.is_empty()
                && input.tls.is_none()
                && input.route.is_none()
                && input.target_route.is_none(),
            "context case cannot define network routes"
        );
        if let Some(url) = &input.url {
            sonjoo::context::validate_url(url)?;
        }
        if let Some(repeat) = &input.append_html {
            ensure!(
                repeat.count > 0
                    && !repeat.text.is_empty()
                    && repeat.text.len().saturating_mul(repeat.count) <= 16 * 1024 * 1024,
                "invalid or oversized HTML repeat"
            );
        }
        ensure!(
            input
                .status
                .is_none_or(|status| (100..=599).contains(&status)),
            "invalid HTTP status"
        );
        ensure!(
            input.response_time_ms.is_none_or(|time| time >= 0.),
            "response time cannot be negative"
        );
        if let Some(tls) = &input.tls_observation {
            ensure!(
                matches!(tls.version.as_str(), "TLS 1.2" | "TLS 1.3"),
                "invalid TLS observation version"
            );
        }
        return Ok(());
    }
    let mut context_fields = input.clone();
    context_fields.routes.clear();
    context_fields.www_routes.clear();
    context_fields.tls = None;
    context_fields.route = None;
    context_fields.target_route = None;
    ensure!(
        context_fields == Input::default(),
        "network cases must collect inputs from routes"
    );
    ensure!(
        input.tls.is_none()
            || (input.www_routes.is_empty() && matches!(mode, Mode::Http | Mode::Crawl)),
        "TLS fixture profiles require one network audit origin"
    );
    if input.tls.is_some() {
        for file in [
            crate::model::TLS_ROOT,
            crate::model::TLS_LEAF,
            crate::model::TLS_KEY,
            crate::model::TLS_UTC_LEAF,
            crate::model::TLS_OTHER_IP_LEAF,
        ] {
            asset_path(file)?;
            assets.insert(file.to_owned());
        }
    }
    let path = input.route.as_deref().unwrap_or("/");
    validate_route(path)?;
    ensure!(
        input.routes.contains_key(path),
        "entry route {path} missing"
    );
    if let Some(path) = &input.target_route {
        validate_route(path)?;
    }
    for (path, route) in input.routes.iter().chain(&input.www_routes) {
        validate_route(path)?;
        ensure!(
            [route.status, route.head_status]
                .into_iter()
                .flatten()
                .all(|status| (100..=599).contains(&status)),
            "invalid HTTP status for {path}"
        );
        ensure!(
            route.delay_ms <= 10_000,
            "fixture response delay exceeds ten seconds"
        );
        for (name, value) in &route.headers {
            reqwest::header::HeaderName::from_bytes(name.as_bytes())?;
            reqwest::header::HeaderValue::from_str(value)?;
        }
        if let Some(asset) = &route.body_file {
            ensure!(
                route.body.is_none(),
                "choose either route body or body_file"
            );
            asset_path(asset)?;
            assets.insert(asset.clone());
        }
    }
    Ok(())
}

#[cfg(test)]
mod schema_tests {
    use super::*;

    #[test]
    fn fixture_repeats_are_literal_and_bounded() {
        let mut text = "a{{repeat:2:ص}}b{{repeat:3:01}}!".to_owned();
        expand_repeats(&mut text).unwrap();
        assert_eq!(text, "aصصb010101!");
        for invalid in [
            "{{repeat:2:x",
            "{{repeat:0:x}}",
            "{{repeat:1:}}",
            "{{repeat:32769:ص}}",
            "{{repeat:65536:a}}{{repeat:1:b}}",
        ] {
            assert!(expand_repeats(&mut invalid.to_owned()).is_err());
        }
    }

    #[test]
    fn rejects_duplicate_keys_inside_dynamic_evidence() {
        let error = serde_json::from_str::<UniqueJson>(
            r#"{"evidence":{"/details/count":2,"/details/count":1}}"#,
        )
        .err()
        .unwrap();
        assert!(error.to_string().contains("duplicate JSON key"));
    }
}
