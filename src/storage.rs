//! Persistence for audit measurements, history and comparisons.
use crate::engine::{self, registry};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
#[derive(Clone)]
pub struct Store {
    pub path: PathBuf,
}
pub fn home() -> PathBuf {
    std::env::var_os("SONJOO_HOME")
        .or_else(|| std::env::var_os("SEO_AUDIT_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let user_home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into()));
            let current = user_home.join(".sonjoo");
            [
                current.clone(),
                user_home.join(".site-bearings"),
                user_home.join(".seo-audit-with-rust"),
            ]
            .into_iter()
            .find(|directory| directory.is_dir())
            .unwrap_or(current)
        })
}
pub fn project_roots(directory: &Path) -> [PathBuf; 1] {
    [directory.join(".sonjoo")]
}
pub fn id() -> String {
    format!(
        "{}-{}",
        chrono::Utc::now().format("%Y-%m-%d"),
        hex::encode(rand::random::<[u8; 3]>())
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
        c.busy_timeout(std::time::Duration::from_millis(500))?;
        c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS native_audits (id INTEGER PRIMARY KEY, audit_id TEXT UNIQUE NOT NULL, domain TEXT NOT NULL, source TEXT NOT NULL, result TEXT NOT NULL);")?;
        initialize_reference_schema(&c)?;
        Ok(c)
    }
    pub fn save(&self, result: &Value, source: &str) -> Result<String> {
        self.save_with(result, source, None, None)
    }
    pub fn save_with(
        &self,
        result: &Value,
        source: &str,
        project: Option<&str>,
        config: Option<&Value>,
    ) -> Result<String> {
        let id = id();
        let mut c = self.connection()?;
        let tx = c.transaction()?;
        insert_reference(&tx, &id, result, source, project, config)?;
        tx.execute(
            "INSERT INTO native_audits(audit_id,domain,source,result)VALUES(?1,?2,?3,?4)",
            params![
                id,
                domain_for_url(result["url"].as_str().unwrap_or(""))?,
                source,
                serde_json::to_string(result)?
            ],
        )?;
        tx.commit()?;
        Ok(id)
    }
    pub fn import_result(
        &self,
        id: &str,
        result: &Value,
        source: &str,
        project: Option<&str>,
    ) -> Result<bool> {
        let mut c = self.connection()?;
        if c.query_row("SELECT 1 FROM audits WHERE audit_id=?1", [id], |_| Ok(()))
            .optional()?
            .is_some()
        {
            return Ok(false);
        }
        let tx = c.transaction()?;
        insert_reference(&tx, id, result, source, project, None)?;
        tx.commit()?;
        Ok(true)
    }
    pub fn raw(&self, id: &str) -> Result<Value> {
        let c = self.connection()?;
        if let Some(raw) = c
            .query_row(
                "SELECT result FROM native_audits WHERE audit_id=?1",
                [id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            return Ok(serde_json::from_str(&raw)?);
        }
        hydrate_reference(&c, id)
    }
    pub(crate) fn crawl_inventory(&self, id: &str) -> Result<Option<(Value, Value)>> {
        let c = self.connection()?;
        let row = c.query_row(
            "SELECT json_extract(extras_json, '$.crawlIndex'), run_json FROM audits WHERE audit_id=?1",
            [id],
            |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?)),
        ).optional()?;
        row.and_then(|(inventory, run)| inventory.map(|data| (data, run)))
            .map(|(data, run)| {
                Ok((
                    serde_json::from_str(&data)?,
                    serde_json::from_str(run.as_deref().unwrap_or("null"))?,
                ))
            })
            .transpose()
    }
    pub fn list(&self, domain: Option<&str>, limit: usize, offset: usize) -> Result<Vec<Value>> {
        self.list_filtered(domain, None, None, limit, offset)
    }
    pub fn list_filtered(
        &self,
        domain: Option<&str>,
        project: Option<&str>,
        since: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Value>> {
        self.list_query(domain, project, since, None, limit, offset)
    }
    pub fn list_with_status(
        &self,
        domain: Option<&str>,
        status: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Value>> {
        self.list_query(domain, None, None, status, limit, offset)
    }
    fn list_query(
        &self,
        domain: Option<&str>,
        project: Option<&str>,
        since: Option<&str>,
        status: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Value>> {
        let c = self.connection()?;
        let old = {
            let mut q=c.prepare("SELECT audit_id,source,result FROM native_audits WHERE audit_id NOT IN(SELECT audit_id FROM audits)ORDER BY id")?;
            let rows = q.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (id, source, raw) in old {
            let mut db = self.connection()?;
            let tx = db.transaction()?;
            insert_reference(
                &tx,
                &id,
                &serde_json::from_str::<Value>(&raw)?,
                &source,
                None,
                None,
            )?;
            tx.commit()?;
        }
        let mut q=c.prepare("SELECT id,audit_id,domain,project_name,start_url,overall_score,pages_audited,passed_count,warning_count,failed_count,started_at,completed_at,status,source,engine_version,json_type(extras_json,'$.crawlIndex')='object' FROM audits WHERE (?1 IS NULL OR domain=?1)AND(?2 IS NULL OR project_name=?2)AND(?3 IS NULL OR started_at>=?3)AND(?4 IS NULL OR status=?4)ORDER BY started_at DESC,id DESC LIMIT ?5 OFFSET ?6")?;
        let rows=q.query_map(params![domain,project,since,status,limit.min(i64::MAX as usize)as i64,offset.min(i64::MAX as usize)as i64],|r|{let mut row=json!({"id":r.get::<_,i64>(0)?,"auditId":r.get::<_,String>(1)?,"domain":r.get::<_,String>(2)?,"projectName":r.get::<_,Option<String>>(3)?,"startUrl":r.get::<_,String>(4)?,"overallScore":r.get::<_,i64>(5)?,"pagesAudited":r.get::<_,i64>(6)?,"passedCount":r.get::<_,i64>(7)?,"warningCount":r.get::<_,i64>(8)?,"failedCount":r.get::<_,i64>(9)?,"startedAt":iso(&r.get::<_,String>(10)?),"completedAt":r.get::<_,Option<String>>(11)?.map(|s|iso(&s)),"status":r.get::<_,String>(12)?,"source":r.get::<_,Option<String>>(13)?,"engineVersion":r.get::<_,Option<String>>(14)?});if r.get::<_,Option<bool>>(15)?.unwrap_or(false){row["hasCrawlInventory"]=json!(true);}Ok(row)})?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn delete(&self, id: &str) -> Result<bool> {
        let mut c = self.connection()?;
        let tx = c.transaction()?;
        let a = tx.execute("DELETE FROM audits WHERE audit_id=?1", [id])?;
        let b = tx.execute("DELETE FROM native_audits WHERE audit_id=?1", [id])?;
        tx.commit()?;
        Ok(a + b > 0)
    }
    pub fn stats(&self) -> Result<Value> {
        let c = self.connection()?;
        let mut out = json!({"path":self.path});
        for table in [
            "audits",
            "audit_categories",
            "audit_results",
            "issues",
            "audit_comparisons",
        ] {
            out[table] = json!(
                c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))?
            );
        }
        out["dbSizeBytes"] = json!(
            c.query_row("PRAGMA page_count", [], |r| r.get::<_, i64>(0))?
                * c.query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))?
        );
        Ok(out)
    }
    pub fn detail(&self, id: &str) -> Result<Value> {
        self.audit_detail(id, true)
    }
    pub fn report(&self, id: &str) -> Result<Value> {
        self.audit_detail(id, false)
    }
    fn audit_detail(&self, id: &str, aggregate: bool) -> Result<Value> {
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
        let mut value = audit_data(raw, meta, aggregate);
        if !aggregate {
            return Ok(value);
        }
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
        for s in self.list_with_status(None, Some("completed"), 1000000, 0)? {
            groups
                .entry(s["domain"].as_str().unwrap().into())
                .or_default()
                .push(s);
        }
        let c = self.connection()?;
        let mut out = vec![];
        for (domain, ss) in groups {
            let mut sparkline = ss
                .iter()
                .take(10)
                .map(|s| s["overallScore"].clone())
                .collect::<Vec<_>>();
            sparkline.reverse();
            // The source dashboard presents the comparison saved with this audit,
            // not a comparison recomputed against subsequently imported history.
            let comparison = c.query_row(
                "SELECT score_delta,new_issues_count,fixed_issues_count FROM audit_comparisons WHERE current_audit_id=?1 ORDER BY id DESC LIMIT 1",
                [ss[0]["id"].as_i64().unwrap()],
                |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, Option<i64>>(2)?)),
            ).optional()?;
            out.push(json!({"domain":domain,"auditCount":ss.len(),"latest":ss[0],"scoreDelta":comparison.as_ref().and_then(|v|v.0),"regressedRules":comparison.as_ref().and_then(|v|v.1),"improvedRules":comparison.as_ref().and_then(|v|v.2),"sparkline":sparkline}));
        }
        out.sort_by(|a, b| {
            b["latest"]["startedAt"]
                .as_str()
                .cmp(&a["latest"]["startedAt"].as_str())
                .then_with(|| b["latest"]["id"].as_i64().cmp(&a["latest"]["id"].as_i64()))
        });
        Ok(out)
    }
    pub fn trend(&self, domain: &str, limit: usize) -> Result<Vec<Value>> {
        let mut out=self.list_with_status(Some(domain),Some("completed"),limit,0)?.into_iter().map(|s|json!({"auditId":s["auditId"],"score":s["overallScore"],"date":s["startedAt"],"engineVersion":s["engineVersion"]})).collect::<Vec<_>>();
        out.reverse();
        Ok(out)
    }
    pub fn compare(&self, current: &str, against: Option<&str>) -> Result<Value> {
        self.compare_audits(current, against, false)
    }
    pub(crate) fn compare_dashboard(&self, current: &str, against: Option<&str>) -> Result<Value> {
        self.compare_audits(current, against, true)
    }
    fn compare_audits(
        &self,
        current: &str,
        against: Option<&str>,
        profiles: bool,
    ) -> Result<Value> {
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
            None=>{let c=self.connection()?;let id:Option<String>=c.query_row("SELECT a.audit_id FROM audits a JOIN audits b ON b.audit_id=?1 WHERE a.domain=b.domain AND a.status='completed' AND a.id!=b.id AND(a.started_at<b.started_at OR(a.started_at=b.started_at AND a.id<b.id))ORDER BY a.started_at DESC,a.id DESC LIMIT 1",[current],|r|r.get(0)).optional()?;self.list(None,1000000,0)?.into_iter().find(|s|id.as_deref()==s["auditId"].as_str())},
        }
        .ok_or_else(|| anyhow!("No earlier audit of this domain"))?;
        let a = self.detail(current)?;
        let b = self.detail(baseline["auditId"].as_str().unwrap())?;
        let differences =
            profiles.then(|| compare_run_profiles(&b["audit"]["run"], &a["audit"]["run"]));
        let mut result = compare_details(a, b, current_meta, baseline);
        if let Some(differences) = differences {
            result["measurementDifferences"] = json!(differences);
        }
        Ok(result)
    }
}
fn summary(n: i64, id: &str, domain: &str, source: &str, result: &Value) -> Value {
    let categories = result["categoryResults"].as_array();
    let count = |key: &str| {
        categories
            .map(|cs| cs.iter().map(|c| c[key].as_u64().unwrap_or(0)).sum::<u64>())
            .unwrap_or(0)
    };
    json!({"id":n,"auditId":id,"domain":domain,"projectName":null,"startUrl":result["url"],"overallScore":result["overallScore"],"pagesAudited":result["crawledPages"],"passedCount":count("passCount"),"warningCount":count("warnCount"),"failedCount":count("failCount"),"startedAt":result["timestamp"],"completedAt":result["timestamp"],"status":"completed","source":source,"engineVersion":format!("rust-{}",env!("CARGO_PKG_VERSION"))})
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
pub fn detail(raw: Value, meta: Value) -> Value {
    audit_data(raw, meta, true)
}
fn audit_data(mut raw: Value, meta: Value, aggregate: bool) -> Value {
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
    if aggregate {
        crate::reports::summary::prepare(&mut raw);
        if let Some(index) = raw.pointer_mut("/extras/crawlIndex") {
            *index = json!({"available":true,"coverage":index["coverage"],"scope":{"mode":index["scope"]["mode"]}});
        }
        let cats = raw["categoryResults"].as_array_mut().unwrap();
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
                worst["priority"]=json!(if measured.is_empty(){0.}else{weight*cw*severity*(affected as f64/measured.len()as f64)*match worst["overridden"]["priority"].as_str(){Some("high")=>4.,Some("low")=>0.25,Some("ignore")=>0.,_=>1.}});
                worst["points"]=json!(if denom>0.&&total_cat_weight>0.&&worst["advisory"]!=true{weight*(failed as f64*100.+(affected-failed)as f64*50.)/denom*(cw/total_cat_weight)}else{0.});
                worst["totalPages"]=json!(rs.len());worst["measuredPages"]=json!(measured.len());worst["affectedPages"]=json!(affected);worst["failedPages"]=json!(failed);worst["notMeasured"]=json!(measured.is_empty());
                let mut samples=rs.iter().collect::<Vec<_>>();samples.sort_by_key(|r|std::cmp::Reverse(rank(r["status"].as_str().unwrap_or(""))));
                worst["samplePages"]=json!(samples.into_iter().take(5).map(|r|{
                    let details=&r["details"];
                    let mut sample=json!({"pageUrl":details["pageUrl"],"status":r["status"],"message":r["message"]});
                    if ["pageType","access","direct"].iter().any(|key| details.get(key).is_some()) {
                        sample["details"]=details.clone();
                    }
                    if r["advisory"]==true {
                        sample["advisory"]=json!(true);
                    }
                    sample
                }).collect::<Vec<_>>());
                worst
            }).collect::<Vec<_>>();
            c["results"] = json!(summaries);
            c.as_object_mut().unwrap().remove("advisoryCount");
        }
        raw["coverage"]["detail"] = json!("aggregated");
    }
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
    let rule_metadata=metadata.iter().filter(|(id,_)|selected.contains(id.as_str())).map(|(id,m)|(id.clone(),json!({"name":m["name"],"description":m["description"],"fix":crate::reports::fix(id)}))).collect::<Map<_,_>>();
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
    sort_category_deltas(&mut deltas);
    json!({"scoreDelta":current["overallScore"].as_i64().unwrap()-previous["overallScore"].as_i64().unwrap(),"engineChanged":!current["engineVersion"].is_null()&&!previous["engineVersion"].is_null()&&current["engineVersion"]!=previous["engineVersion"],"current":current,"previous":previous,"categoryDeltas":deltas,"rules":{"regressed":regressed,"improved":improved,"added":added,"removed":removed}})
}

fn sort_category_deltas(deltas: &mut [Value]) {
    let weights = engine::categories()
        .into_iter()
        .map(|c| {
            (
                c["id"].as_str().unwrap().to_owned(),
                c["weight"].as_i64().unwrap_or(0),
            )
        })
        .collect::<HashMap<_, _>>();
    deltas.sort_by_key(|c| {
        std::cmp::Reverse(
            weights
                .get(c["categoryId"].as_str().unwrap_or(""))
                .copied()
                .unwrap_or(0),
        )
    });
}

const REFERENCE_SCHEMA: &str = r###"PRAGMA foreign_keys=ON;
CREATE TABLE IF NOT EXISTS audits (
      id INTEGER PRIMARY KEY,
      audit_id TEXT NOT NULL UNIQUE,
      domain TEXT NOT NULL,
      project_name TEXT,
      crawl_id TEXT,
      start_url TEXT NOT NULL,
      overall_score INTEGER NOT NULL,
      total_rules INTEGER DEFAULT 0,
      passed_count INTEGER DEFAULT 0,
      warning_count INTEGER DEFAULT 0,
      failed_count INTEGER DEFAULT 0,
      pages_audited INTEGER DEFAULT 1,
      config_json TEXT,
      started_at TEXT DEFAULT (datetime('now')),
      completed_at TEXT,
      status TEXT DEFAULT 'running'
    );
CREATE TABLE IF NOT EXISTS audit_categories (
      id INTEGER PRIMARY KEY,
      audit_id INTEGER NOT NULL REFERENCES audits(id) ON DELETE CASCADE,
      category_id TEXT NOT NULL,
      category_name TEXT NOT NULL,
      score INTEGER NOT NULL,
      weight INTEGER NOT NULL,
      pass_count INTEGER DEFAULT 0,
      warn_count INTEGER DEFAULT 0,
      fail_count INTEGER DEFAULT 0,
      UNIQUE(audit_id, category_id)
    );
CREATE TABLE IF NOT EXISTS audit_results (
      id INTEGER PRIMARY KEY,
      audit_id INTEGER NOT NULL REFERENCES audits(id) ON DELETE CASCADE,
      category_id TEXT NOT NULL,
      rule_id TEXT NOT NULL,
      rule_name TEXT NOT NULL,
      page_url TEXT NOT NULL,
      page_url_hash TEXT NOT NULL,
      status TEXT NOT NULL,
      score INTEGER NOT NULL,
      message TEXT NOT NULL,
      details_json TEXT,
      executed_at TEXT DEFAULT (datetime('now'))
    );
CREATE TABLE IF NOT EXISTS audit_link_scores (
      audit_id INTEGER NOT NULL REFERENCES audits(id) ON DELETE CASCADE,
      url TEXT NOT NULL,
      score REAL NOT NULL
    );
CREATE TABLE IF NOT EXISTS audit_custom_values (
      audit_id INTEGER NOT NULL REFERENCES audits(id) ON DELETE CASCADE,
      extraction TEXT NOT NULL,
      url TEXT NOT NULL,
      position INTEGER NOT NULL,
      value TEXT NOT NULL
    );
CREATE TABLE IF NOT EXISTS issues (
      id INTEGER PRIMARY KEY,
      audit_id INTEGER NOT NULL REFERENCES audits(id) ON DELETE CASCADE,
      rule_id TEXT NOT NULL,
      category_id TEXT NOT NULL,
      severity TEXT NOT NULL,
      title TEXT NOT NULL,
      description TEXT,
      affected_pages_count INTEGER DEFAULT 1,
      affected_pages_json TEXT,
      fix_suggestion TEXT,
      priority_score INTEGER DEFAULT 0
    );
CREATE TABLE IF NOT EXISTS audit_comparisons (
      id INTEGER PRIMARY KEY,
      current_audit_id INTEGER REFERENCES audits(id) ON DELETE CASCADE,
      previous_audit_id INTEGER REFERENCES audits(id) ON DELETE CASCADE,
      domain TEXT NOT NULL,
      score_delta INTEGER NOT NULL,
      category_deltas_json TEXT,
      new_issues_count INTEGER DEFAULT 0,
      fixed_issues_count INTEGER DEFAULT 0,
      compared_at TEXT DEFAULT (datetime('now'))
    );
CREATE INDEX IF NOT EXISTS idx_audit_link_scores_audit ON audit_link_scores(audit_id);
CREATE INDEX IF NOT EXISTS idx_audit_custom_values_audit ON audit_custom_values(audit_id);
CREATE INDEX IF NOT EXISTS idx_audits_domain ON audits(domain);
CREATE INDEX IF NOT EXISTS idx_audits_started ON audits(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_audits_score ON audits(overall_score);
CREATE INDEX IF NOT EXISTS idx_audits_status ON audits(status);
CREATE INDEX IF NOT EXISTS idx_categories_audit ON audit_categories(audit_id);
CREATE INDEX IF NOT EXISTS idx_results_audit ON audit_results(audit_id);
CREATE INDEX IF NOT EXISTS idx_results_rule ON audit_results(audit_id, rule_id);
CREATE INDEX IF NOT EXISTS idx_results_status ON audit_results(audit_id, status);
CREATE INDEX IF NOT EXISTS idx_results_page ON audit_results(audit_id, page_url_hash);
CREATE INDEX IF NOT EXISTS idx_issues_audit ON issues(audit_id);
CREATE INDEX IF NOT EXISTS idx_issues_severity ON issues(audit_id, severity);
CREATE INDEX IF NOT EXISTS idx_issues_priority ON issues(audit_id, priority_score DESC);
CREATE INDEX IF NOT EXISTS idx_comparisons_current ON audit_comparisons(current_audit_id);
CREATE INDEX IF NOT EXISTS idx_comparisons_domain ON audit_comparisons(domain);"###;
const PROJECT_SCHEMA: &str = r###"
-- Enable WAL mode for concurrent reads during writes
PRAGMA journal_mode = WAL;

-- Enable foreign key constraints
PRAGMA foreign_keys = ON;

-- Projects table - represents a single domain/website
CREATE TABLE IF NOT EXISTS projects (
    id INTEGER PRIMARY KEY,
    domain TEXT NOT NULL UNIQUE,
    name TEXT,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now')),
    config_json TEXT
);

-- Crawls table - represents a single crawl session
CREATE TABLE IF NOT EXISTS crawls (
    id INTEGER PRIMARY KEY,
    crawl_id TEXT NOT NULL UNIQUE,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    start_url TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'running',
    started_at TEXT DEFAULT (datetime('now')),
    completed_at TEXT,
    config_json TEXT,
    stats_json TEXT,
    error_message TEXT
);

-- Pages table - stores crawled page data with optional compressed HTML
CREATE TABLE IF NOT EXISTS pages (
    id INTEGER PRIMARY KEY,
    crawl_id INTEGER NOT NULL REFERENCES crawls(id) ON DELETE CASCADE,
    url TEXT NOT NULL,
    url_hash TEXT NOT NULL,
    status_code INTEGER DEFAULT 0,
    depth INTEGER DEFAULT 0,
    content_type TEXT,
    html BLOB,
    html_compressed INTEGER DEFAULT 0,
    html_size INTEGER,
    headers_json TEXT,
    load_time_ms INTEGER,
    ttfb_ms INTEGER,
    cwv_lcp REAL,
    cwv_cls REAL,
    cwv_inp REAL,
    cwv_fcp REAL,
    cwv_ttfb REAL,
    error_message TEXT,
    crawled_at TEXT DEFAULT (datetime('now')),
    UNIQUE(crawl_id, url_hash)
);

-- Links table - stores links found on pages
CREATE TABLE IF NOT EXISTS links (
    id INTEGER PRIMARY KEY,
    page_id INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    href TEXT NOT NULL,
    href_hash TEXT NOT NULL,
    anchor_text TEXT,
    is_internal INTEGER DEFAULT 0,
    is_nofollow INTEGER DEFAULT 0,
    rel_value TEXT,
    target_status_code INTEGER,
    target_error TEXT
);

-- Images table - stores images found on pages
CREATE TABLE IF NOT EXISTS images (
    id INTEGER PRIMARY KEY,
    page_id INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    src TEXT NOT NULL,
    src_hash TEXT NOT NULL,
    alt TEXT,
    has_alt INTEGER DEFAULT 0,
    width TEXT,
    height TEXT,
    is_lazy_loaded INTEGER DEFAULT 0,
    loading_attr TEXT,
    srcset TEXT,
    file_size INTEGER,
    format TEXT
);

-- Frontier table - queue for resumable crawling
CREATE TABLE IF NOT EXISTS frontier (
    id INTEGER PRIMARY KEY,
    crawl_id INTEGER NOT NULL REFERENCES crawls(id) ON DELETE CASCADE,
    url TEXT NOT NULL,
    url_hash TEXT NOT NULL,
    depth INTEGER DEFAULT 0,
    priority INTEGER DEFAULT 0,
    status TEXT DEFAULT 'pending',
    discovered_at TEXT DEFAULT (datetime('now')),
    UNIQUE(crawl_id, url_hash)
);

-- Indexes for common queries
CREATE INDEX IF NOT EXISTS idx_crawls_project ON crawls(project_id);
CREATE INDEX IF NOT EXISTS idx_crawls_status ON crawls(status);
CREATE INDEX IF NOT EXISTS idx_crawls_started ON crawls(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_pages_crawl ON pages(crawl_id);
CREATE INDEX IF NOT EXISTS idx_pages_status ON pages(crawl_id, status_code);
CREATE INDEX IF NOT EXISTS idx_pages_url_hash ON pages(url_hash);
CREATE INDEX IF NOT EXISTS idx_links_page ON links(page_id);
CREATE INDEX IF NOT EXISTS idx_links_internal ON links(page_id, is_internal);
CREATE INDEX IF NOT EXISTS idx_images_page ON images(page_id);
CREATE INDEX IF NOT EXISTS idx_frontier_crawl ON frontier(crawl_id);
CREATE INDEX IF NOT EXISTS idx_frontier_status ON frontier(crawl_id, status);
"###;

fn initialize_reference_schema(c: &Connection) -> Result<()> {
    c.execute_batch(REFERENCE_SCHEMA)?;
    for (table, column, kind) in [
        ("audit_results", "weight", "INTEGER"),
        ("audits", "source", "TEXT"),
        ("audits", "engine_version", "TEXT"),
        ("audits", "run_json", "TEXT"),
        ("audits", "extras_json", "TEXT"),
        ("audit_results", "reason", "TEXT"),
        ("audit_results", "advisory", "INTEGER"),
    ] {
        let exists = {
            let mut q = c.prepare(&format!("PRAGMA table_info({table})"))?;
            let rows = q.query_map([], |r| r.get::<_, String>(1))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
                .contains(&column.to_owned())
        };
        if !exists {
            if let Err(error) = c.execute(
                &format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"),
                [],
            ) {
                if !error.to_string().contains("duplicate column name") {
                    return Err(error.into());
                }
            }
        }
    }
    c.execute_batch("CREATE TRIGGER IF NOT EXISTS native_audit_source_delete AFTER DELETE ON audits BEGIN DELETE FROM native_audits WHERE audit_id=OLD.audit_id; END;")?;
    Ok(())
}
fn iso(raw: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|t| {
            t.with_timezone(&chrono::Utc)
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        })
        .or_else(|_| {
            chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S").map(|t| {
                t.and_utc()
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            })
        })
        .unwrap_or_else(|_| raw.to_owned())
}
fn domain_for_url(raw: &str) -> Result<String> {
    let url = url::Url::parse(raw)?;
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("URL hostname is missing"))?
        .to_ascii_lowercase();
    Ok(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}
pub(crate) fn scrub_url(raw: &str) -> String {
    if let Ok(mut url) = url::Url::parse(raw) {
        if !url.username().is_empty() || url.password().is_some() {
            let _ = url.set_username("");
            let _ = url.set_password(None);
            return url.to_string();
        }
    }
    raw.into()
}
fn stored_extras(result: &Value) -> Value {
    let mut out = result["extras"].as_object().cloned().unwrap_or_default();
    out.remove("linkScores");
    for key in ["scoreCap", "waivedCaps", "ruleCoverage"] {
        if let Some(v) = result.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    if let Some(state) = result.get("completionState") {
        let mut completion = json!({"state":state});
        for key in [
            "attempted",
            "measured",
            "rateLimited",
            "failed",
            "notFetched",
        ] {
            if let Some(v) = result["coverage"].get(key) {
                completion[key] = v.clone();
            }
        }
        out.insert("completion".into(), completion);
    }
    let mut overrides = Map::new();
    for category in result["categoryResults"].as_array().into_iter().flatten() {
        for r in category["results"].as_array().into_iter().flatten() {
            if let Some(mark) = r.get("overridden") {
                overrides.insert(r["ruleId"].as_str().unwrap_or("").into(), mark.clone());
            }
        }
    }
    if !overrides.is_empty() {
        out.insert("overrides".into(), Value::Object(overrides));
    }
    if let Some(custom) = out.get_mut("custom") {
        for e in custom["extractions"].as_array_mut().into_iter().flatten() {
            let n = e["pages"].as_array().map(Vec::len).unwrap_or(0);
            e["pages"] = json!([]);
            e["pageCount"] = json!(n);
        }
    }
    for value in out.values_mut() {
        let bytes = serde_json::to_vec(value).map(|b| b.len()).unwrap_or(0);
        if bytes > 1024 * 1024 {
            *value = json!({"truncated":true,"bytes":bytes});
        }
    }
    if out.is_empty() {
        Value::Null
    } else {
        Value::Object(out)
    }
}
fn insert_reference(
    c: &Connection,
    id: &str,
    result: &Value,
    source: &str,
    project: Option<&str>,
    config: Option<&Value>,
) -> Result<()> {
    let url = scrub_url(
        result["url"]
            .as_str()
            .ok_or_else(|| anyhow!("Audit URL is missing"))?,
    );
    let domain = domain_for_url(&url)?;
    let categories = result["categoryResults"]
        .as_array()
        .ok_or_else(|| anyhow!("Audit categories are missing"))?;
    let total = |field: &str| {
        categories
            .iter()
            .map(|c| c[field].as_i64().unwrap_or(0))
            .sum::<i64>()
    };
    let count = categories
        .iter()
        .map(|c| c["results"].as_array().map(Vec::len).unwrap_or(0))
        .sum::<usize>();
    let timestamp = result["timestamp"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(engine::now);
    let extras = stored_extras(result);
    let mut public = config.cloned();
    if let Some(o) = public.as_mut().and_then(Value::as_object_mut) {
        o.remove("_runtime");
    }
    c.execute("INSERT INTO audits(audit_id,domain,project_name,start_url,overall_score,total_rules,passed_count,warning_count,failed_count,pages_audited,config_json,started_at,completed_at,status,source,engine_version,run_json,extras_json)VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12,'completed',?13,?14,?15,?16)",params![id,domain,project,url,result["overallScore"].as_i64().unwrap_or(0),count as i64,total("passCount"),total("warnCount"),total("failCount"),result["crawledPages"].as_i64().unwrap_or(1),public.as_ref().map(serde_json::to_string).transpose()?,timestamp,source,format!("rust-{}",env!("CARGO_PKG_VERSION")),result.get("run").map(serde_json::to_string).transpose()?,if extras.is_null(){None}else{Some(serde_json::to_string(&extras)?)}])?;
    let row = c.last_insert_rowid();
    let defs = engine::categories();
    let rules = engine::registry();
    for category in categories {
        let cid = category["categoryId"].as_str().unwrap_or("");
        let def = defs.iter().find(|d| d["id"] == cid);
        c.execute("INSERT INTO audit_categories(audit_id,category_id,category_name,score,weight,pass_count,warn_count,fail_count)VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![row,cid,def.and_then(|d|d["name"].as_str()).unwrap_or(cid),category["score"].as_i64().unwrap_or(0),def.and_then(|d|d["weight"].as_i64()).unwrap_or(0),category["passCount"].as_i64().unwrap_or(0),category["warnCount"].as_i64().unwrap_or(0),category["failCount"].as_i64().unwrap_or(0)])?;
        for r in category["results"].as_array().into_iter().flatten() {
            let rid = r["ruleId"].as_str().unwrap_or("");
            let page = scrub_url(r["details"]["pageUrl"].as_str().unwrap_or(&url));
            let hash = hex::encode(Sha256::digest(page.as_bytes()));
            let mut details = r.get("details").cloned();
            if let Some(d) = details.as_mut().filter(|d| d.is_object()) {
                d["pageUrl"] = json!(page);
            }
            c.execute("INSERT INTO audit_results(audit_id,category_id,rule_id,rule_name,page_url,page_url_hash,status,score,message,details_json,weight,reason,advisory)VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",params![row,cid,rid,rules.iter().find(|m|m["id"]==rid).and_then(|m|m["name"].as_str()).unwrap_or(rid),page,&hash[..16],r["status"].as_str().unwrap_or("not-measured"),r["score"].as_i64().unwrap_or(50),r["message"].as_str().unwrap_or(""),details.as_ref().map(serde_json::to_string).transpose()?,r["weight"].as_i64(),r["reason"].as_str(),if r["advisory"]==true{Some(1)}else{None}])?;
        }
    }
    if let Some(scores) = result["extras"]["linkScores"].as_object() {
        for (url, score) in scores {
            c.execute(
                "INSERT INTO audit_link_scores(audit_id,url,score)VALUES(?1,?2,?3)",
                params![row, scrub_url(url), score.as_f64()],
            )?;
        }
    }
    for e in result["extras"]["custom"]["extractions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        for p in e["pages"].as_array().into_iter().flatten() {
            for (pos, value) in p["values"].as_array().into_iter().flatten().enumerate() {
                c.execute("INSERT INTO audit_custom_values(audit_id,extraction,url,position,value)VALUES(?1,?2,?3,?4,?5)",params![row,e["name"].as_str(),p["url"].as_str(),pos as i64,value.as_str().unwrap_or("")])?;
            }
        }
    }
    if let Some((previous, before)) = c.query_row(
        "SELECT a.id,a.overall_score FROM audits a JOIN audits b ON b.id=?2 WHERE a.domain=?1 AND a.status='completed' AND a.id!=b.id AND(a.started_at<b.started_at OR(a.started_at=b.started_at AND a.id<b.id))ORDER BY a.started_at DESC,a.id DESC LIMIT 1",
        params![domain, row],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    ).optional()? {
        let mut deltas = Vec::new();
        for category in categories {
            let cid = category["categoryId"].as_str().unwrap_or("");
            let old = c.query_row("SELECT score FROM audit_categories WHERE audit_id=?1 AND category_id=?2", params![previous,cid], |r| r.get::<_, i64>(0)).optional()?.unwrap_or(0);
            deltas.push(json!({"categoryId":cid,"categoryName":defs.iter().find(|d|d["id"]==cid).and_then(|d|d["name"].as_str()).unwrap_or(cid),"previousScore":old,"currentScore":category["score"],"delta":category["score"].as_i64().unwrap_or(0)-old}));
        }
        sort_category_deltas(&mut deltas);
        // Match upstream's distinct-rule joins, including rules missing from one
        // run and per-page mixtures of failing and non-failing observations.
        let new_issues = c.query_row(
            "SELECT COUNT(DISTINCT c.rule_id) FROM audit_results c LEFT JOIN audit_results p ON c.rule_id=p.rule_id AND p.audit_id=?1 WHERE c.audit_id=?2 AND c.status='fail' AND(p.id IS NULL OR p.status!='fail')",
            params![previous, row], |r| r.get::<_, i64>(0),
        )?;
        let fixed_issues = c.query_row(
            "SELECT COUNT(DISTINCT p.rule_id) FROM audit_results p LEFT JOIN audit_results c ON p.rule_id=c.rule_id AND c.audit_id=?1 WHERE p.audit_id=?2 AND p.status='fail' AND(c.id IS NULL OR c.status!='fail')",
            params![row, previous], |r| r.get::<_, i64>(0),
        )?;
        c.execute("INSERT INTO audit_comparisons(current_audit_id,previous_audit_id,domain,score_delta,category_deltas_json,new_issues_count,fixed_issues_count)VALUES(?1,?2,?3,?4,?5,?6,?7)", params![row,previous,domain,result["overallScore"].as_i64().unwrap_or(0)-before,serde_json::to_string(&deltas)?,new_issues,fixed_issues])?;
    }
    Ok(())
}
fn hydrate_reference(c: &Connection, id: &str) -> Result<Value> {
    let(row,url,score,pages,timestamp,run,extras):(i64,String,i64,i64,String,Option<String>,Option<String>)=c.query_row("SELECT id,start_url,overall_score,pages_audited,started_at,run_json,extras_json FROM audits WHERE audit_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)))?;
    let mut categories = Vec::new();
    let mut cq=c.prepare("SELECT category_id,score,pass_count,warn_count,fail_count FROM audit_categories WHERE audit_id=?1 ORDER BY id")?;
    let rows = cq.query_map([row], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    let mut urls = Vec::new();
    for cat in rows {
        let (cid, score, passed, warned, failed) = cat?;
        let mut q=c.prepare("SELECT rule_id,status,score,message,details_json,weight,reason,advisory,page_url FROM audit_results WHERE audit_id=?1 AND category_id=?2 ORDER BY id")?;
        let rows = q.query_map(params![row, cid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, String>(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (rid, status, score, message, details, weight, reason, advisory, page) = r?;
            if !urls.contains(&page) {
                urls.push(page.clone());
            }
            let mut r = json!({"ruleId":rid,"status":status,"score":score,"message":message});
            r["details"] = details
                .map(|s| serde_json::from_str::<Value>(&s))
                .transpose()?
                .unwrap_or_else(|| json!({}));
            r["details"]["pageUrl"] = json!(page);
            if let Some(w) = weight {
                r["weight"] = json!(w)
            }
            if let Some(reason) = reason {
                r["reason"] = json!(reason)
            }
            if advisory == Some(1) {
                r["advisory"] = json!(true)
            }
            out.push(r);
        }
        let n = out
            .iter()
            .filter(|r| r["status"] == "not-measured" || r["weight"] == 0)
            .count();
        categories.push(json!({"categoryId":cid,"score":score,"passCount":passed,"warnCount":warned,"failCount":failed,"notMeasuredCount":n,"results":out}));
    }
    let mut result = json!({"schemaVersion":1,"url":url,"overallScore":score,"crawledPages":pages,"timestamp":iso(&timestamp),"categoryResults":categories,"coverage":{"pages":urls,"detail":"per-page"}});
    if let Some(run) = run {
        result["run"] = serde_json::from_str::<Value>(&run)?;
    }
    if let Some(extras) = extras {
        result["extras"] = serde_json::from_str::<Value>(&extras)?;
        for key in ["scoreCap", "waivedCaps", "ruleCoverage"] {
            if let Some(v) = result["extras"].get(key) {
                result[key] = v.clone();
            }
        }
        if let Some(state) = result["extras"]["completion"].get("state") {
            result["completionState"] = state.clone();
        }
    }
    let mut scores = Map::new();
    let mut q = c.prepare("SELECT url,score FROM audit_link_scores WHERE audit_id=?1")?;
    for r in q.query_map([row], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))? {
        let (u, v) = r?;
        scores.insert(u, json!(v));
    }
    if !scores.is_empty() {
        result["extras"]["linkScores"] = Value::Object(scores);
    }
    let mut values: HashMap<String, Vec<Value>> = HashMap::new();
    let mut q = c.prepare(
        "SELECT extraction,url,value FROM audit_custom_values WHERE audit_id=?1 ORDER BY rowid",
    )?;
    for r in q.query_map([row], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (name, url, value) = r?;
        let pages = values.entry(name).or_default();
        if let Some(last) = pages.last_mut().filter(|p| p["url"] == url) {
            last["values"].as_array_mut().unwrap().push(json!(value));
        } else {
            pages.push(json!({"url":url,"values":[value]}));
        }
    }
    for e in result["extras"]["custom"]["extractions"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        let name = e["name"].as_str().unwrap_or("").to_owned();
        *e = json!({"name":name,"pages":values.remove(&name).unwrap_or_default()});
    }
    let overrides = result["extras"]["overrides"].clone();
    for category in result["categoryResults"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        for r in category["results"].as_array_mut().into_iter().flatten() {
            if let Some(mark) = overrides.get(r["ruleId"].as_str().unwrap_or("")) {
                r["overridden"] = mark.clone();
            }
        }
    }
    if let Some(completion) = result["extras"].get("completion").cloned() {
        for key in [
            "attempted",
            "measured",
            "rateLimited",
            "failed",
            "notFetched",
        ] {
            if let Some(v) = completion.get(key) {
                result["coverage"][key] = v.clone();
            }
        }
    }
    Ok(result)
}
pub fn transient_detail_with_state(result: Value, id: &str, state: &Value) -> Value {
    let mut detail = transient_detail(result, id);
    let meta = &mut detail["audit"];
    for k in ["passedCount", "warningCount", "failedCount", "totalRules"] {
        meta[k] = json!(0);
    }
    meta["startedAt"] = state["startedAt"].clone();
    meta["completedAt"] = state["finishedAt"].clone();
    let mut run = json!({});
    for k in [
        "crawl",
        "maxPages",
        "concurrency",
        "measureCwv",
        "mobile",
        "simulateInteraction",
        "categories",
        "timeout",
    ] {
        run[k] = state["args"][k].clone();
    }
    meta["run"] = run;
    detail
}

/// Known material measurement changes, in upstream presentation order.
pub fn compare_run_profiles(previous: &Value, current: &Value) -> Vec<Value> {
    fn canonical(v: &Value) -> Value {
        match v {
            Value::Object(o) => {
                let sorted = o
                    .iter()
                    .map(|(k, v)| (k.clone(), canonical(v)))
                    .collect::<std::collections::BTreeMap<_, _>>();
                Value::Object(sorted.into_iter().collect())
            }
            Value::Array(a) => json!(a.iter().map(canonical).collect::<Vec<_>>()),
            _ => v.clone(),
        }
    }
    fn render(key: &str, value: &Value) -> String {
        if value.is_null() {
            return "not recorded".into();
        }
        if let Some(a) = value.as_array() {
            if key == "enableRules" && a == &vec![json!("*")] {
                return "all".into();
            }
            if a.is_empty() {
                return if key == "disableRules" { "none" } else { "all" }.into();
            }
            return a
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string())
                })
                .collect::<Vec<_>>()
                .join(", ");
        }
        if let Some(o) = value.as_object() {
            return if o.is_empty() {
                "defaults".into()
            } else {
                canonical(value).to_string()
            };
        }
        value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string())
    }
    if !previous.is_object() || !current.is_object() {
        return Vec::new();
    }
    [
        ("measureCwv", "Core Web Vitals", true),
        ("crawl", "crawl mode", false),
        ("mobile", "mobile parity", true),
        ("simulateInteraction", "simulated interaction", true),
        ("categories", "categories", true),
        ("scoringVersion", "scoring model", true),
        ("enableRules", "enabled rules", true),
        ("disableRules", "disabled rules", true),
        ("maxPages", "page limit", false),
        ("concurrency", "crawl concurrency", false),
        ("timeout", "request timeout", false),
        ("maxDuration", "crawl time limit", false),
        ("crawlFilters", "crawl URL filters", false),
        ("staging", "staging mode", true),
        ("ruleOptions", "rule options", true),
    ]
    .into_iter()
    .filter_map(|(key, label, material)| {
        let default = match key {
            "staging" => json!(false),
            "ruleOptions" => json!({}),
            _ => Value::Null,
        };
        let a = render(
            key,
            previous
                .get(key)
                .filter(|v| !v.is_null())
                .unwrap_or(&default),
        );
        let b = render(
            key,
            current
                .get(key)
                .filter(|v| !v.is_null())
                .unwrap_or(&default),
        );
        (a != b).then(|| json!({"option":label,"previous":a,"current":b,"material":material}))
    })
    .collect()
}
pub fn list_rule_ids(category: Option<&str>) -> Vec<Value> {
    let mut out = registry()
        .into_iter()
        .filter(|r| category.is_none_or(|c| r["category"] == c))
        .map(|r| json!({"id":r["id"],"name":r["name"],"category":r["category"]}))
        .collect::<Vec<_>>();
    out.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    out
}
pub fn unknown_rule(id: &str) -> String {
    fn distance(a: &str, b: &str) -> usize {
        let b = b.chars().collect::<Vec<_>>();
        let mut p = (0..=b.len()).collect::<Vec<_>>();
        for (i, a) in a.chars().enumerate() {
            let mut n = vec![i + 1];
            for (j, b) in b.iter().enumerate() {
                n.push(
                    (n[j] + 1)
                        .min(p[j + 1] + 1)
                        .min(p[j] + usize::from(a != *b)),
                );
            }
            p = n;
        }
        p[b.len()]
    }
    let needle = id.to_ascii_lowercase();
    let budget = needle.len().div_ceil(6).max(2) as f64;
    let mut scored = list_rule_ids(None)
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .map(|candidate| {
            let lower = candidate.to_ascii_lowercase();
            let d = if lower.contains(&needle) || needle.contains(&lower) {
                0.5
            } else {
                distance(&needle, &lower) as f64
            };
            (candidate, d)
        })
        .filter(|(_, d)| *d <= budget)
        .collect::<Vec<_>>();
    scored.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let best = scored.first().map(|s| s.1).unwrap_or(0.);
    let close = scored
        .into_iter()
        .filter(|s| s.1 <= best + 1.)
        .take(3)
        .map(|s| s.0)
        .collect::<Vec<_>>();
    format!(
        "Unknown rule id \"{id}\".{} Run `sonjoo explain --list` for every id.",
        if close.is_empty() {
            String::new()
        } else {
            format!(" Did you mean: {}?", close.join(", "))
        }
    )
}
pub fn explain_rule(id: &str) -> Result<Value> {
    let rule = registry()
        .into_iter()
        .find(|r| r["id"] == id)
        .ok_or_else(|| anyhow!(unknown_rule(id)))?;
    let category = engine::categories()
        .into_iter()
        .find(|c| c["id"] == rule["category"]);
    let options=rule["options"].as_object().map(|o|o.iter().map(|(key,spec)|{let mut v=json!({"key":key,"type":spec["type"],"default":spec["default"],"description":spec["description"]});for key in["min","max"]{if let Some(value)=spec.get(key){v[key]=value.clone();}}v}).collect::<Vec<_>>()).unwrap_or_default();
    let mut out = json!({"id":id,"name":rule["name"],"category":rule["category"],"categoryName":category.as_ref().map(|c|c["name"].clone()).unwrap_or_else(||rule["category"].clone()),"weight":rule["weight"],"categoryWeight":category.as_ref().map(|c|c["weight"].clone()).unwrap_or(json!(0)),"description":rule["description"],"fix":crate::reports::fix(id),"advisory":rule["advisory"]==true,"requiresRender":rule["requiresRender"]==true,"options":options,"overrideExample":format!("[rules.override]\n\"{id}\" = {{ priority = \"low\" }}    # high | normal | low | ignore\n# \"{id}\" = {{ fail_ci = true }}  # exit 1 when it fails, at any score")});
    if !options.is_empty() {
        let mut lines = vec![format!("[rule_options.\"{id}\"]")];
        for option in options {
            lines.push(format!(
                "{} = {}",
                option["key"].as_str().unwrap(),
                option["default"]
            ));
        }
        out["optionsExample"] = json!(lines.join("\n"));
    }
    Ok(out)
}
pub fn format_explanation(e: &Value) -> String {
    let text = |k: &str| e[k].as_str().unwrap_or("");
    let mut lines = vec![
        format!("{}: {}", text("id"), text("name")),
        format!(
            "Category: {} ({}, {}% of the score)",
            text("categoryName"),
            text("category"),
            e["categoryWeight"]
        ),
        if e["advisory"] == true {
            format!("Weight: {} within the category once promoted. Advisory: reported, not counted in the score yet",e["weight"])
        } else {
            format!("Weight: {} within the category", e["weight"])
        },
    ];
    if e["requiresRender"] == true {
        lines.push(
            "Needs a browser render: run with --render, or it is reported as not measured".into(),
        );
    }
    lines.extend([
        String::new(),
        text("description").into(),
        String::new(),
        format!("How to fix: {}", text("fix")),
    ]);
    if let Some(options) = e["options"].as_array().filter(|a| !a.is_empty()) {
        lines.extend([String::new(), "Options:".into()]);
        for o in options {
            let range = if o.get("min").is_some() || o.get("max").is_some() {
                format!(
                    ", {} to {}",
                    o.get("min").map(Value::to_string).unwrap_or("-inf".into()),
                    o.get("max").map(Value::to_string).unwrap_or("inf".into())
                )
            } else {
                String::new()
            };
            lines.push(format!(
                "  {} ({}, default {}{}): {}",
                o["key"].as_str().unwrap_or(""),
                o["type"].as_str().unwrap_or(""),
                o["default"],
                range,
                o["description"].as_str().unwrap_or("")
            ));
        }
    }
    lines.extend([
        String::new(),
        "Configure it in sonjoo.toml:".into(),
        text("overrideExample").into(),
    ]);
    if let Some(example) = e["optionsExample"].as_str() {
        lines.extend([String::new(), example.into()]);
    }
    lines.join("\n")
}
pub fn migrate_crawl(v: &Value) -> Result<bool> {
    let url = v["url"]
        .as_str()
        .ok_or_else(|| anyhow!("Stored crawl URL is missing"))?;
    let domain = domain_for_url(url)?;
    let safe = regex::Regex::new(r"[^a-z0-9.-]")?.replace_all(&domain, "_");
    let safe = regex::Regex::new(r"\.+")?.replace_all(&safe, ".");
    let safe = regex::Regex::new(r"_+")?.replace_all(&safe, "_");
    let dir = home()
        .join("projects")
        .join(safe.trim_matches(['.', '_', '-']));
    std::fs::create_dir_all(&dir)?;
    let mut c = Connection::open(dir.join("project.db"))?;
    c.execute_batch(PROJECT_SCHEMA)?;
    let id = v["id"]
        .as_str()
        .or_else(|| v["crawlId"].as_str())
        .ok_or_else(|| anyhow!("Stored crawl ID is missing"))?;
    if c.query_row("SELECT 1 FROM crawls WHERE crawl_id=?1", [id], |_| Ok(()))
        .optional()?
        .is_some()
    {
        return Ok(false);
    }
    let tx = c.transaction()?;
    tx.execute(
        "INSERT OR IGNORE INTO projects(domain,name,config_json)VALUES(?1,?2,?3)",
        params![
            domain,
            v["project"].as_str(),
            v.get("config").map(serde_json::to_string).transpose()?
        ],
    )?;
    let project = tx.query_row("SELECT id FROM projects WHERE domain=?1", [&domain], |r| {
        r.get::<_, i64>(0)
    })?;
    let timestamp = v["timestamp"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(engine::now);
    tx.execute("INSERT INTO crawls(crawl_id,project_id,start_url,status,started_at,completed_at,config_json,stats_json)VALUES(?1,?2,?3,'completed',?4,?4,?5,?6)",params![id,project,scrub_url(url),timestamp,v.get("config").map(serde_json::to_string).transpose()?,v.get("stats").map(serde_json::to_string).transpose()?])?;
    let crawl = tx.last_insert_rowid();
    for page in v["pages"].as_array().into_iter().flatten() {
        let url = scrub_url(
            page["url"]
                .as_str()
                .ok_or_else(|| anyhow!("Stored page URL is missing"))?,
        );
        let html = page["html"].as_str().unwrap_or("");
        let hash = hex::encode(Sha256::digest(url.as_bytes()));
        let mut headers = page.get("headers").cloned().unwrap_or_else(|| json!({}));
        if let Some(o) = headers.as_object_mut() {
            o.retain(|k, _| {
                ![
                    "set-cookie",
                    "cookie",
                    "authorization",
                    "proxy-authorization",
                ]
                .contains(&k.to_ascii_lowercase().as_str())
            });
        }
        tx.execute("INSERT INTO pages(crawl_id,url,url_hash,status_code,depth,content_type,html,html_compressed,html_size,headers_json,load_time_ms,cwv_lcp,cwv_cls,cwv_inp,cwv_fcp,cwv_ttfb)VALUES(?1,?2,?3,?4,?5,?6,?7,0,?8,?9,?10,?11,?12,?13,?14,?15)",params![crawl,url,&hash[..16],page["status"].as_i64().or_else(||page["statusCode"].as_i64()).unwrap_or(200),page["depth"].as_i64().unwrap_or(0),headers["content-type"].as_str(),html.as_bytes(),html.len()as i64,serde_json::to_string(&headers)?,page["loadTime"].as_f64(),page["cwv"]["lcp"].as_f64(),page["cwv"]["cls"].as_f64(),page["cwv"]["inp"].as_f64(),page["cwv"]["fcp"].as_f64(),page["cwv"]["ttfb"].as_f64()])?;
        let page_id = tx.last_insert_rowid();
        let parsed = crate::context::Context::from_html(&url, html);
        for link in parsed.links {
            let hash = hex::encode(Sha256::digest(link.href.as_bytes()));
            tx.execute("INSERT INTO links(page_id,href,href_hash,anchor_text,is_internal,is_nofollow)VALUES(?1,?2,?3,?4,?5,?6)",params![page_id,scrub_url(&link.href),&hash[..16],link.text,i64::from(link.is_internal),i64::from(link.is_no_follow)])?;
        }
        for image in parsed.images {
            let hash = hex::encode(Sha256::digest(image.src.as_bytes()));
            tx.execute("INSERT INTO images(page_id,src,src_hash,alt,has_alt,width,height,is_lazy_loaded)VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![page_id,image.src,&hash[..16],image.alt,i64::from(image.has_alt),image.width,image.height,i64::from(image.is_lazy_loaded)])?;
        }
    }
    tx.commit()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upstream_delete_does_not_resurrect_dual_write() {
        let path = std::env::temp_dir().join(format!("seo-delete-{}.db", id()));
        let store = Store::at(path.clone()).unwrap();
        let result = audit_for(vec![result_for("pass", "Present", "https://example.com/")]);
        let audit = store.save(&result, "cli").unwrap();
        Connection::open(&path)
            .unwrap()
            .execute("DELETE FROM audits WHERE audit_id=?1", [&audit])
            .unwrap();
        assert!(store.list(None, 100, 0).unwrap().is_empty());
        assert!(store.raw(&audit).is_err());
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn domains_uses_saved_comparison_and_completed_history() {
        let path = std::env::temp_dir().join(format!("seo-domains-{}.db", id()));
        let store = Store::at(path.clone()).unwrap();
        let mut latest = audit_for(vec![result_for("pass", "Present", "https://example.com/")]);
        latest["timestamp"] = json!("2026-11-24T00:00:00.000Z");
        let latest_id = store.save(&latest, "cli").unwrap();
        let mut older = latest.clone();
        older["timestamp"] = json!("2026-11-23T00:00:00.000Z");
        older["overallScore"] = json!(25);
        store
            .import_result("older-import", &older, "cli", None)
            .unwrap();
        let domain = &store.domains().unwrap()[0];
        assert_eq!(domain["auditCount"], 2);
        assert_eq!(domain["latest"]["auditId"], latest_id);
        for key in ["scoreDelta", "regressedRules", "improvedRules"] {
            assert!(
                domain[key].is_null(),
                "{key} must stay null without a saved comparison"
            );
        }
        let c = store.connection().unwrap();
        c.execute("INSERT INTO audit_comparisons(current_audit_id,previous_audit_id,domain,score_delta,new_issues_count,fixed_issues_count)SELECT a.id,b.id,a.domain,7,3,2 FROM audits a,audits b WHERE a.audit_id=?1 AND b.audit_id='older-import'", [&latest_id]).unwrap();
        let mut incomplete = latest.clone();
        incomplete["timestamp"] = json!("2026-11-25T00:00:00.000Z");
        store
            .import_result("incomplete", &incomplete, "cli", None)
            .unwrap();
        c.execute(
            "UPDATE audits SET status='failed' WHERE audit_id='incomplete'",
            [],
        )
        .unwrap();
        let domain = &store.domains().unwrap()[0];
        assert_eq!(domain["auditCount"], 2);
        assert_eq!(domain["latest"]["auditId"], latest_id);
        assert_eq!(domain["scoreDelta"], 7);
        assert_eq!(domain["regressedRules"], 3);
        assert_eq!(domain["improvedRules"], 2);
        assert_eq!(domain["sparkline"], json!([25, 75]));
        assert_eq!(store.trend("example.com", 10).unwrap().len(), 2);
        drop(c);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn saved_comparisons_match_executed_source_goldens() {
        let golden: Value =
            serde_json::from_str(include_str!("../tests/fixtures/comparison-reference.json"))
                .unwrap();
        for case in golden["cases"].as_array().unwrap() {
            let path = std::env::temp_dir().join(format!("seo-comparison-{}.db", id()));
            let store = Store::at(path.clone()).unwrap();
            store
                .import_result("before", &case["before"], "cli", None)
                .unwrap();
            store
                .import_result("after", &case["after"], "cli", None)
                .unwrap();
            let c = store.connection().unwrap();
            let actual = c.query_row("SELECT score_delta,category_deltas_json,new_issues_count,fixed_issues_count FROM audit_comparisons ORDER BY id DESC LIMIT 1", [], |r| Ok(json!({"scoreDelta":r.get::<_,i64>(0)?,"categoryDeltas":serde_json::from_str::<Value>(&r.get::<_,String>(1)?).unwrap(),"newIssuesCount":r.get::<_,i64>(2)?,"fixedIssuesCount":r.get::<_,i64>(3)?}))).unwrap();
            assert_eq!(actual, case["expected"], "{}", case["name"]);
            let before = c
                .query_row("SELECT count(*) FROM audit_comparisons", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap();
            let mut first = store.compare("after", Some("before")).unwrap();
            assert!(!first["engineChanged"].as_bool().unwrap());
            c.execute(
                "UPDATE audits SET engine_version=NULL WHERE audit_id='before'",
                [],
            )
            .unwrap();
            first = store.compare("after", Some("before")).unwrap();
            assert!(!first["engineChanged"].as_bool().unwrap());
            assert_eq!(first["categoryDeltas"], case["expected"]["categoryDeltas"]);
            assert_eq!(
                c.query_row("SELECT count(*) FROM audit_comparisons", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                before,
                "comparison reads must not store rows"
            );
            drop(c);
            let _ = std::fs::remove_file(path);
        }
    }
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
