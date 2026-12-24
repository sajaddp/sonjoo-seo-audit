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
    lookup(&url, device, input["fallback"] == true, |body| {
        let response = client
            .post("https://chromeuxreport.googleapis.com/v1/records:queryRecord")
            .header("X-Goog-Api-Key", &key)
            .json(body)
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
        Ok((status.as_u16(), value))
    })
}

fn lookup(
    url: &url::Url,
    device: &str,
    fallback: bool,
    mut fetch: impl FnMut(&Value) -> Result<(u16, Value)>,
) -> Result<Value> {
    let metrics = [
        "largest_contentful_paint",
        "interaction_to_next_paint",
        "cumulative_layout_shift",
    ];
    for field in ["url", "origin"] {
        if field == "origin" && !fallback {
            break;
        }
        let address = if field == "url" {
            url.to_string()
        } else {
            url.origin().ascii_serialization()
        };
        let mut body = json!({"metrics":metrics,"formFactor":device});
        body[field] = json!(address);
        let (status, value) = fetch(&body)?;
        if status == 404 && value["error"]["status"] == "NOT_FOUND" {
            continue;
        }
        ensure!(
            (200..300).contains(&status),
            "CrUX request rejected (HTTP {}). Check your key, API access and quota.",
            status
        );
        let record = &value["record"];
        ensure!(
            ["firstDate", "lastDate"]
                .iter()
                .all(|date| ["year", "month", "day"]
                    .iter()
                    .all(|key| record["collectionPeriod"][date][key].is_u64()))
                && record["metrics"].is_object(),
            "Incomplete CrUX response."
        );
        let p75 = metrics.map(|name| record["metrics"][name]["percentiles"]["p75"].clone());
        return Ok(
            json!({"scope":field,"address":address,"device":device,"period":record["collectionPeriod"],"p75":p75}),
        );
    }
    Ok(json!({"scope":"no-data","device":device}))
}

#[test]
fn field_data_falls_back_only_for_a_missing_page_when_requested() {
    let url = url::Url::parse("https://example.test/a").unwrap();
    let missing = json!({"error":{"status":"NOT_FOUND"}});
    let date = json!({"year":2026,"month":12,"day":12});
    let mut calls = 0;
    let data=lookup(&url,"PHONE",true,|req|{
        calls+=1;
        assert_eq!(req["formFactor"],"PHONE");
        if calls==1 {
            assert_eq!(req["url"],url.as_str());
            return Ok((404,missing.clone()));
        }
        assert_eq!(req["origin"],"https://example.test");
        Ok((200,json!({"record":{"collectionPeriod":{"firstDate":date,"lastDate":date},
        "metrics":{"largest_contentful_paint":{"percentiles":{"p75":2000}},"cumulative_layout_shift":{"percentiles":{"p75":"0.02"}}}}})))
    }).unwrap();
    assert_eq!(data["scope"], "origin");
    assert_eq!(data["p75"], json!([2000, null, "0.02"]));
    let no_data = lookup(&url, "DESKTOP", false, |req| {
        assert!(req["origin"].is_null());
        Ok((404, missing.clone()))
    })
    .unwrap();
    assert_eq!(no_data["scope"], "no-data");
    for status in [200, 403, 429, 500] {
        assert!(
            lookup(&url, "PHONE", true, |req| {
                assert!(req["origin"].is_null());
                Ok((status, json!({})))
            })
            .is_err()
        );
    }
}
