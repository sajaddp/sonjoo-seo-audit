//! SQLite persistence owned by this port; does not overwrite SEOmator's database.
use crate::engine::{self, registry};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};
use std::{collections::HashMap, path::PathBuf};
#[derive(Clone)]
pub struct Store {
    pub path: PathBuf,
}
pub fn home() -> PathBuf {
    std::env::var_os("SEO_AUDIT_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into()))
                .join(".seo-audit-with-rust")
        })
}
pub fn id() -> String {
    format!(
        "{}-{}",
        chrono::Utc::now().format("%Y-%m-%d"),
        hex::encode(rand::random::<[u8; 6]>())
    )
}
impl Store {
    pub fn open() -> Result<Self> {
        Self::at(home().join("audits.db"))
    }
    pub fn at(path: PathBuf) -> Result<Self> {
        if let Some(parent) = path.parent() {
            let existed = parent.exists();
            std::fs::create_dir_all(parent)?;
            #[cfg(unix)]
            if !existed {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        let s = Self { path };
        s.connection()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&s.path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(s)
    }
    fn connection(&self) -> Result<Connection> {
        let c = Connection::open(&self.path)?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS native_audits (id INTEGER PRIMARY KEY, audit_id TEXT UNIQUE NOT NULL, domain TEXT NOT NULL, source TEXT NOT NULL, result TEXT NOT NULL);")?;
        Ok(c)
    }
    pub fn save(&self, result: &Value, source: &str) -> Result<String> {
        let id = id();
        let domain = url::Url::parse(result["url"].as_str().unwrap_or(""))?
            .host_str()
            .unwrap_or("")
            .to_string();
        self.connection()?.execute(
            "INSERT INTO native_audits(audit_id,domain,source,result) VALUES(?1,?2,?3,?4)",
            params![id, domain, source, serde_json::to_string(result)?],
        )?;
        Ok(id)
    }
    pub fn raw(&self, id: &str) -> Result<Value> {
        let c = self.connection()?;
        let s: String = c.query_row(
            "SELECT result FROM native_audits WHERE audit_id=?1",
            [id],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&s)?)
    }
    pub fn list(&self, domain: Option<&str>, limit: usize, offset: usize) -> Result<Vec<Value>> {
        let c = self.connection()?;
        let mut q=c.prepare("SELECT id,audit_id,domain,source,result FROM native_audits WHERE (?1 IS NULL OR domain=?1) ORDER BY id DESC LIMIT ?2 OFFSET ?3")?;
        let rows = q.query_map(params![domain, limit as i64, offset as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut out = vec![];
        for row in rows {
            let (n, id, domain, source, s) = row?;
            out.push(summary(
                n,
                &id,
                &domain,
                &source,
                &serde_json::from_str(&s)?,
            ));
        }
        Ok(out)
    }
    pub fn delete(&self, id: &str) -> Result<bool> {
        Ok(self
            .connection()?
            .execute("DELETE FROM native_audits WHERE audit_id=?1", [id])?
            > 0)
    }
    pub fn detail(&self, id: &str) -> Result<Value> {
        let raw = self.raw(id)?;
        let summaries = self.list(None, i64::MAX as usize, 0)?;
        let mut meta = summaries
            .into_iter()
            .find(|s| s["auditId"] == id)
            .ok_or_else(|| anyhow!("not-found"))?;
        meta["totalRules"] = json!(raw["categoryResults"]
            .as_array()
            .map(|cs| cs
                .iter()
                .map(|c| c["results"].as_array().map(Vec::len).unwrap_or(0))
                .sum::<usize>())
            .unwrap_or(0));
        meta["run"] = raw["run"].clone();
        let mut value = detail(raw, meta);
        let result = value["result"]
            .as_object_mut()
            .expect("audit result object");
        for key in ["schemaVersion", "page", "run", "gate", "warnings"] {
            result.remove(key);
        }
        let mut extras = result
            .get("extras")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for key in ["scoreCap", "waivedCaps"] {
            if let Some(v) = result.get(key) {
                extras.insert(key.into(), v.clone());
            }
        }
        if !extras.is_empty() {
            result.insert("extras".into(), Value::Object(extras));
        }
        Ok(value)
    }
    pub fn domains(&self) -> Result<Vec<Value>> {
        let mut groups: HashMap<String, Vec<Value>> = HashMap::new();
        for s in self.list(None, 1000000, 0)? {
            groups
                .entry(s["domain"].as_str().unwrap().into())
                .or_default()
                .push(s);
        }
        let mut out = vec![];
        for (domain, ss) in groups {
            let previous = ss.get(1);
            let mut sparkline = ss
                .iter()
                .take(10)
                .map(|s| s["overallScore"].clone())
                .collect::<Vec<_>>();
            sparkline.reverse();
            let cmp = previous.and_then(|p| {
                self.compare(
                    ss[0]["auditId"].as_str().unwrap(),
                    Some(p["auditId"].as_str().unwrap()),
                )
                .ok()
            });
            out.push(json!({"domain":domain,"auditCount":ss.len(),"latest":ss[0],"scoreDelta":previous.map(|p|ss[0]["overallScore"].as_i64().unwrap()-p["overallScore"].as_i64().unwrap()),"regressedRules":cmp.as_ref().map(|c|c["rules"]["regressed"].as_array().unwrap().len()),"improvedRules":cmp.as_ref().map(|c|c["rules"]["improved"].as_array().unwrap().len()),"sparkline":sparkline}));
        }
        out.sort_by(|a, b| {
            b["latest"]["startedAt"]
                .as_str()
                .cmp(&a["latest"]["startedAt"].as_str())
        });
        Ok(out)
    }
    pub fn trend(&self, domain: &str, limit: usize) -> Result<Vec<Value>> {
        let mut out=self.list(Some(domain),limit,0)?.into_iter().map(|s|json!({"auditId":s["auditId"],"score":s["overallScore"],"date":s["startedAt"],"engineVersion":s["engineVersion"]})).collect::<Vec<_>>();
        out.reverse();
        Ok(out)
    }
    pub fn compare(&self, current: &str, against: Option<&str>) -> Result<Value> {
        let current_meta = self
            .list(None, 1000000, 0)?
            .into_iter()
            .find(|s| s["auditId"] == current)
            .ok_or_else(|| anyhow!("not-found"))?;
        let baseline = match against {
            Some(id) => self
                .list(None, 1000000, 0)?
                .into_iter()
                .find(|s| s["auditId"] == id),
            None => self
                .list(current_meta["domain"].as_str(), 1000000, 0)?
                .into_iter()
                .find(|s| s["id"].as_i64() < current_meta["id"].as_i64()),
        }
        .ok_or_else(|| anyhow!("No earlier audit of this domain"))?;
        let a = self.detail(current)?;
        let b = self.detail(baseline["auditId"].as_str().unwrap())?;
        Ok(compare_details(a, b, current_meta, baseline))
    }
}
fn summary(n: i64, id: &str, domain: &str, source: &str, result: &Value) -> Value {
    let categories = result["categoryResults"].as_array();
    let count = |key: &str| {
        categories
            .map(|cs| cs.iter().map(|c| c[key].as_u64().unwrap_or(0)).sum::<u64>())
            .unwrap_or(0)
    };
    json!({"id":n,"auditId":id,"domain":domain,"projectName":null,"startUrl":result["url"],"overallScore":result["overallScore"],"pagesAudited":result["crawledPages"],"passedCount":count("passCount"),"warningCount":count("warnCount"),"failedCount":count("failCount"),"startedAt":result["timestamp"],"completedAt":result["timestamp"],"status":"completed","source":source,"engineVersion":format!("rust-{}+reference-8.0.1",env!("CARGO_PKG_VERSION"))})
}
pub fn transient_detail(result: Value, run_id: &str) -> Value {
    let domain = url::Url::parse(result["url"].as_str().unwrap_or(""))
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();
    let mut meta = summary(0, run_id, &domain, "dashboard", &result);
    meta["totalRules"] = json!(result["categoryResults"]
        .as_array()
        .map(|cs| cs
            .iter()
            .map(|c| c["results"].as_array().map(Vec::len).unwrap_or(0))
            .sum::<usize>())
        .unwrap_or(0));
    meta["run"] = result["run"].clone();
    detail(result, meta)
}
fn rank(status: &str) -> u8 {
    match status {
        "fail" => 3,
        "warn" => 2,
        "pass" => 1,
        _ => 0,
    }
}
pub fn detail(mut raw: Value, meta: Value) -> Value {
    let metadata = registry()
        .into_iter()
        .map(|m| (m["id"].as_str().unwrap().to_string(), m))
        .collect::<HashMap<_, _>>();
    let cat_weights = engine::categories()
        .into_iter()
        .map(|c| {
            (
                c["id"].as_str().unwrap().to_string(),
                c["weight"].as_f64().unwrap(),
            )
        })
        .collect::<HashMap<_, _>>();
    if let Some(cats) = raw["categoryResults"].as_array_mut() {
        let total_cat_weight = cats
            .iter()
            .map(|c| {
                cat_weights
                    .get(c["categoryId"].as_str().unwrap())
                    .copied()
                    .unwrap_or(0.)
            })
            .sum::<f64>();
        for c in cats {
            let cid = c["categoryId"].as_str().unwrap().to_string();
            let cw = cat_weights.get(&cid).copied().unwrap_or(0.);
            let mut groups: Vec<(String, Vec<Value>)> = vec![];
            for r in c["results"].as_array().unwrap() {
                let id = r["ruleId"].as_str().unwrap();
                if let Some(g) = groups.iter_mut().find(|g| g.0 == id) {
                    g.1.push(r.clone());
                } else {
                    groups.push((id.into(), vec![r.clone()]));
                }
            }
            let denom = groups
                .iter()
                .map(|(id, rs)| {
                    metadata
                        .get(id)
                        .map(|m| m["weight"].as_f64().unwrap_or(1.))
                        .unwrap_or(1.)
                        * rs.iter()
                            .filter(|r| {
                                r["status"] != "not-measured"
                                    && r["weight"] != 0
                                    && r["advisory"] != true
                            })
                            .count() as f64
                })
                .sum::<f64>();
            let summaries=groups.into_iter().map(|(id,rs)|{
                let measured=rs.iter().filter(|r|r["status"]!="not-measured"&&r["weight"]!=0).collect::<Vec<_>>();
                let affected=measured.iter().filter(|r|r["status"]!="pass").count();
                let failed=measured.iter().filter(|r|r["status"]=="fail").count();
                let mut worst=rs.iter().fold(&rs[0],|best,r|if rank(r["status"].as_str().unwrap_or(""))>rank(best["status"].as_str().unwrap_or("")){r}else{best}).clone();
                let m=metadata.get(&id);
                let weight=m.map(|m|m["weight"].as_f64().unwrap_or(1.)).unwrap_or(1.);
                let severity=match worst["status"].as_str(){Some("fail")=>1.,Some("warn")=>0.5,_=>0.};
                worst["ruleName"]=m.map(|m|m["name"].clone()).unwrap_or_else(||json!(id));
                worst["weight"]=json!(if measured.is_empty(){0}else{1});
                if measured.is_empty(){
                    if let Some(reason)=rs.iter().filter_map(|r|r["reason"].as_str()).max(){worst["reason"]=json!(reason);}
                }else{worst.as_object_mut().unwrap().remove("reason");}
                worst["priority"]=json!(if measured.is_empty(){0.}else{weight*cw*severity*(affected as f64/measured.len()as f64)});
                worst["points"]=json!(if denom>0.&&total_cat_weight>0.&&worst["advisory"]!=true{weight*(failed as f64*100.+(affected-failed)as f64*50.)/denom*(cw/total_cat_weight)}else{0.});
                worst["totalPages"]=json!(rs.len());worst["measuredPages"]=json!(measured.len());worst["affectedPages"]=json!(affected);worst["failedPages"]=json!(failed);worst["notMeasured"]=json!(measured.is_empty());
                let mut samples=rs.iter().collect::<Vec<_>>();samples.sort_by_key(|r|std::cmp::Reverse(rank(r["status"].as_str().unwrap_or(""))));
                worst["samplePages"]=json!(samples.into_iter().take(5).map(|r|json!({"pageUrl":r["details"]["pageUrl"],"status":r["status"],"message":r["message"]})).collect::<Vec<_>>());
                worst
            }).collect::<Vec<_>>();
            c["results"] = json!(summaries);
            c.as_object_mut().unwrap().remove("advisoryCount");
        }
    }
    raw["coverage"]["detail"] = json!("aggregated");
    let fixes: Value = serde_json::from_str(include_str!("../assets/report/fixes.json"))
        .unwrap_or_else(|_| json!({}));
    let selected = raw["categoryResults"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| {
            c["results"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|r| r["ruleId"].as_str())
        })
        .collect::<std::collections::HashSet<_>>();
    let rule_metadata=metadata.iter().filter(|(id,_)|selected.contains(id.as_str())).map(|(id,m)|(id.clone(),json!({"name":m["name"],"description":m["description"],"fix":fixes.get(id).cloned().unwrap_or_else(||json!("Review this check and address the reported issue."))}))).collect::<Map<_,_>>();
    json!({"audit":meta,"result":raw,"ruleMetadata":rule_metadata,"categoryWeights":cat_weights})
}
fn compare_details(a: Value, b: Value, current: Value, previous: Value) -> Value {
    let flatten = |d: &Value| {
        d["result"]["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| {
                c["results"].as_array().unwrap().iter().map(move |r| {
                    (
                        r["ruleId"].as_str().unwrap().to_string(),
                        (c["categoryId"].clone(), r.clone()),
                    )
                })
            })
            .collect::<HashMap<_, _>>()
    };
    let aa = flatten(&a);
    let bb = flatten(&b);
    let mut regressed = vec![];
    let mut improved = vec![];
    let mut added = vec![];
    let mut removed = vec![];
    for (id, (cat, r)) in &aa {
        if r["notMeasured"] == true {
            continue;
        }
        let old = bb
            .get(id)
            .map(|(_, old)| old)
            .filter(|old| old["notMeasured"] != true);
        let change = json!({"ruleId":id,"ruleName":r["ruleName"],"categoryId":cat,"from":old.map(|r|r["status"].clone()),"to":r["status"],"message":r["message"],"affectedPages":r["affectedPages"],"totalPages":r["totalPages"]});
        if let Some(old) = old {
            let current_rank = rank(r["status"].as_str().unwrap());
            let previous_rank = rank(old["status"].as_str().unwrap());
            if current_rank > previous_rank {
                regressed.push(change);
            } else if current_rank < previous_rank {
                let mut change = change;
                change["message"] = old["message"].clone();
                improved.push(change);
            }
        } else {
            added.push(change);
        }
    }
    for (id, (cat, old)) in &bb {
        if old["notMeasured"] == true {
            continue;
        }
        let current = aa.get(id).map(|(_, r)| r);
        if current.is_some_and(|r| r["notMeasured"] != true) {
            continue;
        }
        removed.push(json!({"ruleId":id,"ruleName":old["ruleName"],"categoryId":cat,"from":old["status"],"to":null,"message":old["message"],"affectedPages":0,"totalPages":current.map(|r|r["totalPages"].clone()).unwrap_or(json!(0))}));
    }
    let severity_order = |a: &Value, b: &Value| {
        rank(b["to"].as_str().unwrap_or("pass"))
            .cmp(&rank(a["to"].as_str().unwrap_or("pass")))
            .then_with(|| a["ruleId"].as_str().cmp(&b["ruleId"].as_str()))
    };
    regressed.sort_by(severity_order);
    added.sort_by(severity_order);
    improved.sort_by(|a, b| a["ruleId"].as_str().cmp(&b["ruleId"].as_str()));
    removed.sort_by(|a, b| a["ruleId"].as_str().cmp(&b["ruleId"].as_str()));
    let mut deltas = vec![];
    for c in a["result"]["categoryResults"].as_array().unwrap() {
        let old = b["result"]["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["categoryId"] == c["categoryId"]);
        let before = old.and_then(|v| v["score"].as_i64()).unwrap_or(0);
        let after = c["score"].as_i64().unwrap_or(0);
        let name = engine::categories()
            .iter()
            .find(|v| v["id"] == c["categoryId"])
            .map(|v| v["name"].clone())
            .unwrap_or_else(|| c["categoryId"].clone());
        deltas.push(json!({"categoryId":c["categoryId"],"categoryName":name,"previousScore":before,"currentScore":after,"delta":after-before}));
    }
    json!({"scoreDelta":current["overallScore"].as_i64().unwrap()-previous["overallScore"].as_i64().unwrap(),"engineChanged":current["engineVersion"]!=previous["engineVersion"],"current":current,"previous":previous,"categoryDeltas":deltas,"rules":{"regressed":regressed,"improved":improved,"added":added,"removed":removed}})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storage_round_trip_and_delete() {
        let path = std::env::temp_dir().join(format!("seo-rust-{}.db", id()));
        let s = Store::at(path.clone()).unwrap();
        let r = json!({"url":"https://example.com","timestamp":engine::now(),"overallScore":75,"crawledPages":1,"categoryResults":[],"coverage":{"pages":["https://example.com"],"detail":"per-page"}});
        let id = s.save(&r, "cli").unwrap();
        assert_eq!(s.raw(&id).unwrap(), r);
        assert_eq!(s.detail(&id).unwrap()["audit"]["overallScore"], 75);
        assert!(s.delete(&id).unwrap());
        assert!(s.raw(&id).is_err());
        let _ = std::fs::remove_file(path);
    }
    fn result_for(status: &str, message: &str, url: &str) -> Value {
        json!({"ruleId":"core-title-present","status":status,"score":if status=="fail"{0}else if status=="pass"{100}else{50},"message":message,"weight":if status=="not-measured"{0}else{25},"details":{"pageUrl":url}})
    }
    fn audit_for(results: Vec<Value>) -> Value {
        json!({"url":"https://example.com/","overallScore":75,"timestamp":"2026-11-23T00:00:00.000Z","crawledPages":results.len(),"categoryResults":[engine::category_result("core",results)],"coverage":{"pages":["https://example.com/"],"detail":"per-page"}})
    }
    #[test]
    fn aggregate_matches_upstream_worst_first_and_sample_contract() {
        let raw = audit_for(vec![
            result_for("pass", "present", "https://example.com/a"),
            result_for("fail", "first missing", "https://example.com/b"),
            result_for("fail", "second missing", "https://example.com/c"),
            result_for("not-measured", "unread", "https://example.com/d"),
        ]);
        let value = detail(raw, json!({}));
        let r = &value["result"]["categoryResults"][0]["results"][0];
        assert_eq!(r["message"], "first missing");
        assert_eq!(r["weight"], 1);
        assert_eq!(r["totalPages"], 4);
        assert_eq!(r["measuredPages"], 3);
        assert_eq!(r["affectedPages"], 2);
        assert_eq!(r["samplePages"].as_array().unwrap().len(), 4);
        assert_eq!(r["samplePages"][0]["pageUrl"], "https://example.com/b");
        assert_eq!(r["samplePages"][3]["status"], "not-measured");
    }
    #[test]
    fn unmeasured_reading_is_added_instead_of_regressed() {
        let a = detail(
            audit_for(vec![result_for("pass", "present", "https://example.com/")]),
            json!({}),
        );
        let b = detail(
            audit_for(vec![result_for(
                "not-measured",
                "unread",
                "https://example.com/",
            )]),
            json!({}),
        );
        let diff = compare_details(a, b, json!({"overallScore":100}), json!({"overallScore":0}));
        assert_eq!(diff["rules"]["added"].as_array().unwrap().len(), 1);
        assert!(diff["rules"]["regressed"].as_array().unwrap().is_empty());
        assert!(diff["rules"]["added"][0]["from"].is_null());
    }
}
