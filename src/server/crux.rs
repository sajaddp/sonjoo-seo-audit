use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::io::Read;

pub(super) fn query(input: Value) -> Result<Value> {
    let mut url = crate::context::validate_url(input["url"].as_str().unwrap_or(""))
        .ok()
        .context("Choose an HTTP or HTTPS page.")?;
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url
                .domain()
                .is_some_and(|host| host.contains('.') && !host.ends_with(".local")),
        "Choose a public page without credentials."
    );
    url.set_fragment(None);
    url.set_query(None);
    let device = input["device"]
        .as_str()
        .filter(|v| matches!(*v, "PHONE" | "DESKTOP" | "TABLET"))
        .context("Select a device.")?;
    let key = std::env::var("SONJOO_CRUX_API_KEY")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .context("Set SONJOO_CRUX_API_KEY and restart Sonjoo to enable this request.")?;
    let client = super::search_console::client()?;
    let metrics = [
        "largest_contentful_paint",
        "interaction_to_next_paint",
        "cumulative_layout_shift",
    ];
    for field in ["url", "origin"] {
        if field == "origin" && input["fallback"] != true {
            break;
        }
        let address = if field == "url" {
            url.to_string()
        } else {
            url.origin().ascii_serialization()
        };
        let mut body = json!({"metrics":metrics,"formFactor":device});
        body[field] = json!(address);
        let response = client
            .post("https://chromeuxreport.googleapis.com/v1/records:queryRecord")
            .header("X-Goog-Api-Key", &key)
            .json(&body)
            .send()
            .ok()
            .context("CrUX request failed. Check connectivity.")?;
        let status = response.status();
        let mut bytes = Vec::new();
        response
            .take(256 * 1024 + 1)
            .read_to_end(&mut bytes)
            .ok()
            .context("Could not read the field data.")?;
        ensure!(bytes.len() <= 256 * 1024, "CrUX response too large.");
        let value: Value = serde_json::from_slice(&bytes)
            .ok()
            .context("Invalid CrUX response.")?;
        if status.as_u16() == 404 && value["error"]["status"] == "NOT_FOUND" {
            continue;
        }
        ensure!(
            status.is_success(),
            "CrUX request rejected (HTTP {}). Check your key, API access and quota.",
            status.as_u16()
        );
        let record = &value["record"];
        ensure!(
            record["collectionPeriod"].is_object() && record["metrics"].is_object(),
            "Incomplete CrUX response."
        );
        let p75 = metrics.map(|name| record["metrics"][name]["percentiles"]["p75"].clone());
        return Ok(
            json!({"scope":field,"address":address,"device":device,"period":record["collectionPeriod"],"p75":p75}),
        );
    }
    Ok(json!({"scope":"no-data","device":device}))
}
