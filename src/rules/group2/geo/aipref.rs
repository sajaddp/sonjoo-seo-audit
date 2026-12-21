//! draft-ietf-aipref-attach-05 and draft-ietf-aipref-vocab-09.
use super::*;
use crate::crawler::{RobotsMatcher, robots_lines, usage_match};
use std::collections::BTreeMap;

const ID: &str = "geo-ai-preferences";
const LABELS: [&str; 3] = ["train-ai", "ai-use", "search"];

#[derive(Default)]
struct Preferences {
    // Separate statements combine by union. Within one dictionary RFC 9651
    // already resolved duplicate keys to their last value.
    flags: [u8; 3],
}
impl Preferences {
    fn merge(&mut self, other: &Self) {
        for (flag, value) in self.flags.iter_mut().zip(other.flags) {
            *flag |= value;
        }
    }
    fn values(&self) -> Value {
        let mut values = json!({});
        for (name, flag) in LABELS.into_iter().zip(self.flags) {
            values[name] = json!(match flag {
                0 => "unknown",
                1 => "allow",
                _ => "disallow",
            });
        }
        values
    }
    fn conflicts(&self) -> Vec<&'static str> {
        LABELS
            .into_iter()
            .zip(self.flags)
            .filter_map(|(name, v)| (v == 3).then_some(name))
            .collect()
    }
}

fn statement(raw: &str) -> (Preferences, Value) {
    let mut prefs = Preferences::default();
    let mut evidence = json!({"value":raw,"state":"invalid"});
    if !raw.is_empty()
        && let Ok(dict) = sfv::Parser::new(raw).parse::<sfv::Dictionary>()
    {
        let mut unknown = Vec::new();
        for (key, value) in &dict {
            let Some(i) = LABELS.iter().position(|k| *k == key.as_str()) else {
                unknown.push(key.as_str());
                continue;
            };
            if let sfv::ListEntry::Item(item) = value {
                prefs.flags[i] = match item.bare_item.as_token().map(|t| t.as_str()) {
                    Some("y") => 1,
                    Some("n") => 2,
                    _ => 0,
                };
            }
        }
        evidence["extensions"] = json!(unknown);
        evidence["preferences"] = prefs.values();
        evidence["state"] = json!(if prefs.flags == [0; 3] {
            "unsupported"
        } else {
            "valid"
        });
    }
    (prefs, evidence)
}

pub(super) fn audit(ctx: &Context) -> Value {
    let (header, header_evidence) =
        ctx.header("content-usage")
            .map(statement)
            .unwrap_or_else(|| {
                (
                    Preferences::default(),
                    json!({"state":if ctx.status==0 {"unavailable"}else{"absent"}}),
                )
            });
    let unavailable =
        ctx.robots_txt.is_none() && !matches!(ctx.robots_response_status, Some(404 | 410));
    let robots = ctx.robots_txt.as_deref().unwrap_or_default();
    let mut declarations = Vec::new();
    let mut matching = BTreeMap::new();
    let mut invalid = header_evidence["state"] == "invalid";
    let url = ctx.document_url();
    for (index, line) in robots_lines(robots).enumerate() {
        let Some((key, value)) = line
            .split('#')
            .next()
            .unwrap_or("")
            .trim_start_matches('\u{feff}')
            .split_once(':')
        else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("content-usage") {
            continue;
        }
        if declarations.len() >= 128 {
            return limit();
        }
        let value = value.trim_matches([' ', '\t']);
        let (pattern, raw) = if value.starts_with('/') {
            value
                .split_once([' ', '\t'])
                .map_or((value, ""), |(p, v)| (p, v.trim_start_matches([' ', '\t'])))
        } else {
            ("", value)
        };
        let (prefs, mut evidence) = statement(raw);
        let line = index + 1;
        evidence["line"] = json!(line);
        evidence["path"] = json!(pattern);
        if evidence["state"] == "invalid" {
            invalid = true;
        }
        if let Some(len) = usage_match(pattern, &url) {
            matching.insert(
                line,
                (len, (evidence["state"] != "invalid").then_some(prefs)),
            );
        }
        declarations.push(evidence);
    }
    let mut details = json!({"header":header_evidence,"robotsStatus":ctx.robots_response_status,
        "robots":if unavailable {"unavailable"} else if declarations.is_empty() {"absent"} else {"present"},
        "scopes":{},"note":"Preferences for this representation. They do not establish compliance, indexing or AI citations."});
    if declarations.is_empty() && ctx.header("content-usage").is_none() {
        return if unavailable || ctx.status == 0 {
            not_measured(
                ID,
                "Could not verify all Content-Usage sources",
                details,
                "could-not-verify",
            )
        } else {
            not_measured(
                ID,
                "No Content-Usage preferences declared",
                details,
                "not-applicable",
            )
        };
    }
    let mut conflict = false;
    if !declarations.is_empty() {
        let Some(scopes) = RobotsMatcher::usage_scopes(robots, &url) else {
            return limit();
        };
        let mut grouped = HashSet::new();
        for (agent, (allowed, lines)) in scopes {
            grouped.extend(lines.iter().copied());
            let mut effective = Preferences::default();
            effective.merge(&header);
            let mut selected = Vec::new();
            if allowed {
                let longest = lines
                    .iter()
                    .filter_map(|k| matching.get(k).map(|p| p.0))
                    .max();
                for &line in &lines {
                    if let Some((len, Some(prefs))) = matching.get(&line)
                        && Some(*len) == longest
                    {
                        effective.merge(prefs);
                        selected.push(line);
                    }
                }
            }
            let conflicts = effective.conflicts();
            conflict |= !conflicts.is_empty();
            details["scopes"][agent] = json!({"crawlAllowed":allowed,"lines":lines,"applied":selected,
                "preferences":effective.values(),"conflicts":conflicts});
        }
        for item in &mut declarations {
            if !grouped.contains(&(item["line"].as_u64().unwrap() as usize)) {
                item["state"] = json!("ungrouped");
                invalid = true;
            }
        }
    }
    details["declarations"] = Value::Array(declarations);
    if invalid {
        warn(
            ID,
            "Check malformed or ungrouped Content-Usage statements",
            details,
        )
    } else if conflict {
        warn(
            ID,
            "Conflicting Content-Usage preferences apply to this page",
            details,
        )
    } else {
        pass(ID, "Content-Usage declarations observed", details)
    }
}

fn limit() -> Value {
    not_measured(
        ID,
        "Content-Usage scope exceeds 128 statements or 64 agents",
        json!({}),
        "could-not-verify",
    )
}
