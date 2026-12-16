//! Private on-disk groups for text, terminal and MCP. The rank index only
//! contains keys. Read the representative and its samples after selection.
use super::*;
use crate::resource::{MemoryBudget, scratch};
use rusqlite::{Connection, OptionalExtension, params};

#[derive(Default)]
struct Window<'a> {
    category: Option<&'a str>,
    status: Option<&'a str>,
    visible: bool,
    rule: Option<&'a str>,
    start: usize,
    limit: Option<usize>,
}
pub(crate) struct Groups {
    db: Connection,
    budget: MemoryBudget,
    samples: usize,
    filter: Option<String>,
}

impl Groups {
    pub(super) fn new(samples: usize, filter: Option<&str>, budget: MemoryBudget) -> Result<Self> {
        let db = scratch()?;
        db.execute_batch(
            "CREATE TABLE focus(category INTEGER,lines TEXT); CREATE INDEX focus_order ON focus(category);
            CREATE TABLE labels(id TEXT PRIMARY KEY,name TEXT) WITHOUT ROWID; CREATE TABLE reps(
            id INTEGER PRIMARY KEY, key TEXT UNIQUE, category TEXT, rule TEXT, status TEXT,
            severity INTEGER, body BLOB, affected INTEGER, unknown INTEGER,
            total INTEGER DEFAULT 0, priority REAL, visible INTEGER, selected INTEGER DEFAULT 0);
            CREATE TABLE measured(category TEXT,rule TEXT,n INTEGER,
                PRIMARY KEY(category,rule)) WITHOUT ROWID;
            CREATE TABLE samples(g INTEGER,detail INTEGER,field TEXT,value TEXT,
                UNIQUE(g,detail,field,value));
            CREATE INDEX sample_order ON samples(g,detail);",
        )?;
        Ok(Self {
            db,
            budget,
            samples,
            filter: filter.map(str::to_owned),
        })
    }
    pub(super) fn focus(&self, index: usize, row: &Value) -> Result<()> {
        let mut lines = summary::evidence_lines(&row["details"]);
        if !lines.is_empty() {
            lines.insert(
                0,
                format!(
                    "{} · {} · {}",
                    s(row, "ruleId"),
                    s(row, "status"),
                    s(row, "message")
                ),
            );
            self.db
                .prepare_cached("INSERT INTO focus VALUES(?,?)")?
                .execute((index, serde_json::to_string(&lines)?))?;
        }
        Ok(())
    }
    pub(super) fn legacy_focus(
        &self,
        result: &Value,
        summary: &Value,
        mut limit: usize,
        mut emit: impl FnMut(String) -> Result<()>,
    ) -> Result<()> {
        if summary["focusEvidence"].is_array() {
            return Ok(());
        }
        let mut query = self
            .db
            .prepare("SELECT lines FROM focus WHERE category=? ORDER BY rowid")?;
        for (i, c) in array(result, "categoryResults").iter().enumerate() {
            if !matches!(s(c, "categoryId"), "eeat" | "geo") {
                continue;
            }
            let mut rows = query.query([i])?;
            while let Some(row) = rows.next()? {
                if limit == 0 {
                    return Ok(());
                }
                for line in serde_json::from_str::<Vec<String>>(row.get_ref(0)?.as_str()?)? {
                    emit(line)?;
                }
                limit -= 1;
            }
        }
        Ok(())
    }
    fn representative(
        &self,
        key: &str,
        cid: &str,
        row: &Value,
        st: &str,
        scope: Option<u64>,
    ) -> Result<i64> {
        if let Some(id) = self
            .db
            .prepare_cached("SELECT id FROM reps WHERE key=?")?
            .query_row([key], |r| r.get(0))
            .optional()?
        {
            return Ok(id);
        }
        let unknown = row["affectedPages"].is_u64() && scope.is_none();
        self.db
            .prepare_cached(
                "INSERT INTO reps(key,category,rule,status,severity,body,affected,unknown)
            VALUES(?,?,?,?,?,?,?,?)",
            )?
            .execute(params![
                key,
                cid,
                s(row, "ruleId"),
                st,
                severity(st),
                serde_json::to_vec(row)?,
                scope.unwrap_or(0),
                unknown
            ])?;
        Ok(self.db.last_insert_rowid())
    }
    fn sample(&self, id: i64, field: Option<&str>, value: &str, count: bool) -> Result<()> {
        if self
            .db
            .prepare_cached("INSERT OR IGNORE INTO samples VALUES(?,?,?,?)")?
            .execute(params![
                id,
                field.is_some(),
                field.unwrap_or_default(),
                value
            ])?
            != 0
            && field.is_none()
        {
            let matched = self.filter.as_ref().is_none_or(|url| url == value);
            self.db.prepare_cached("UPDATE reps SET total=total+1,affected=affected+?, selected=selected OR ? WHERE id=?")?
                .execute((count,matched,id))?;
        }
        Ok(())
    }

    pub(super) fn record(&self, cid: &str, row: &Value) -> Result<()> {
        if status(row) != "not-measured" {
            self.db
                .prepare_cached(
                    "INSERT INTO measured VALUES(?,?,1)
                ON CONFLICT(category,rule) DO UPDATE SET n=n+1",
                )?
                .execute((cid, s(row, "ruleId")))?;
        }
        observations(cid, row, |key, example, st, scope| {
            let id = self.representative(&key, cid, example, st, scope)?;
            pages(example, st, |page, count| {
                self.sample(id, None, page, count)
            })
        })
    }

    pub(super) fn terminal(&self, cid: &str, row: &Value) -> Result<()> {
        let st = status(row);
        let id = s(row, "ruleId");
        let key = serde_json::to_string(&(cid, id, st, normalize_message(s(row, "message"))))?;
        let rule = serde_json::json!({"ruleId":row["ruleId"],"message":row["message"],
            "scoringRole":row["scoringRole"],"priority":row["priority"],"overridden":row["overridden"]});
        let group = self.representative(&key, cid, &rule, st, None)?;
        if let Some(page) = row
            .pointer("/details/pageUrl")
            .or_else(|| row.pointer("/details/url"))
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
        {
            self.sample(group, None, page, true)?;
        } else if let Some(details) = row["details"].as_object()
            && self
                .db
                .prepare_cached("SELECT total=0 FROM reps WHERE id=?")?
                .query_row([group], |r| r.get::<_, bool>(0))?
        {
            for (field, val) in details {
                if field != "pageUrl" && field != "url" {
                    self.sample(group, Some(field), &display(val), false)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn finish(&self, result: &Value, archive: bool) -> Result<()> {
        let mut lease = self.budget.acquire("finding group", 0)?;
        let mut query = self
            .db
            .prepare("SELECT id,category,body FROM reps ORDER BY id")?;
        let mut cursor = query.query([])?;
        let mut update = self
            .db
            .prepare("UPDATE reps SET priority=?,visible=? WHERE id=?")?;
        while let Some(row) = cursor.next()? {
            let cid = row.get_ref(1)?.as_str()?;
            let category = if archive {
                s(
                    &result["categoryResults"][cid.parse::<usize>()?],
                    "categoryId",
                )
            } else {
                cid
            };
            let raw = row.get_ref(2)?.as_blob()?;
            lease.cover_json(raw)?;
            let rule = crate::engine::parse_preserved_row::<Value>(raw)?;
            update.execute((
                finding_priority(&rule, scoring_impacts(result)),
                !is_current_focus_observation(result, category),
                row.get::<_, i64>(0)?,
            ))?;
        }
        if archive {
            for (i, c) in array(result, "categoryResults").iter().enumerate() {
                self.db.execute(
                    "INSERT INTO labels VALUES(?,?)",
                    (i.to_string(), s(c, "categoryId")),
                )?;
            }
        }
        self.db.execute_batch(
            "CREATE INDEX ranking ON reps(severity,priority DESC,affected DESC,rule,id);",
        )?;
        Ok(())
    }

    pub(super) fn count(&self, status: Option<&str>) -> Result<usize> {
        Ok(self.db.query_row(
            "SELECT count(*) FROM reps WHERE visible AND severity<2 AND (?1 IS NULL OR status=?1)",
            [status],
            |r| r.get(0),
        )?)
    }

    pub(super) fn visit(
        &self,
        category: Option<&str>,
        status: Option<&str>,
        visible: bool,
        visit: impl FnMut(Finding) -> Result<bool>,
    ) -> Result<()> {
        self.scan(
            Window {
                category,
                status,
                visible,
                ..Default::default()
            },
            visit,
        )
    }

    pub(crate) fn window(
        &self,
        rule: Option<&str>,
        status: Option<&str>,
        range: std::ops::Range<usize>,
        mut visit: impl FnMut(Value) -> Result<()>,
    ) -> Result<()> {
        self.scan(
            Window {
                rule,
                status,
                start: range.start,
                limit: Some(range.len()),
                ..Default::default()
            },
            |f| {
                visit(finding_json(f))?;
                Ok(true)
            },
        )
    }

    fn scan(&self, w: Window<'_>, mut visit: impl FnMut(Finding) -> Result<bool>) -> Result<()> {
        let mut query=self.db.prepare("SELECT r.id,coalesce(l.name,r.category),r.status,r.body,r.affected,r.unknown,r.total,r.priority,coalesce(m.n,0)
            FROM reps r INDEXED BY ranking LEFT JOIN measured m ON m.category=r.category AND m.rule=r.rule
            LEFT JOIN labels l ON l.id=r.category
            WHERE (?1 IS NULL OR r.category=?1) AND (?2 IS NULL OR r.status=?2)
                AND (NOT ?3 OR (visible AND severity<2)) AND (?4 IS NULL OR selected) AND (?5 IS NULL OR r.rule=?5)
            ORDER BY severity,priority DESC,affected DESC,r.rule,r.id LIMIT ?6 OFFSET ?7")?;
        let mut cursor = query.query(params![
            w.category,
            w.status,
            w.visible,
            self.filter,
            w.rule,
            w.limit.map_or(-1, |v| v as i64),
            w.start
        ])?;
        let mut lease = self.budget.acquire("group reader", 0)?;
        let mut pages = self.db.prepare(
            "SELECT value FROM samples WHERE g=?1 AND detail=0 AND (?2 IS NULL OR value=?2)
                ORDER BY rowid LIMIT ?3",
        )?;
        while let Some(row) = cursor.next()? {
            let id = row.get::<_, i64>(0)?;
            let raw = row.get_ref(3)?.as_blob()?;
            lease.cover_json(raw)?;
            let mut rule = crate::engine::parse_preserved_row::<Value>(raw)?;
            let measured_pages = rule["measuredPages"].as_u64().unwrap_or(row.get(8)?);
            if self.samples == usize::MAX {
                decorate(&mut rule);
            }
            let mut sample = pages.query(params![
                id,
                self.filter,
                i64::try_from(self.samples).unwrap_or(-1)
            ])?;
            let mut urls = Vec::new();
            while let Some(page) = sample.next()? {
                urls.push(page.get(0)?);
            }
            let finding = Finding {
                ordinal: id,
                rule,
                category: row.get(1)?,
                status: row.get(2)?,
                pages: urls,
                page_count: row.get(4)?,
                unknown_scope: row.get(5)?,
                unique_pages: row.get(6)?,
                priority: row.get(7)?,
                measured_pages,
            };
            if !visit(finding)? {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn details(&self, id: i64) -> Result<(usize, Vec<String>)> {
        let count = self
            .db
            .prepare_cached("SELECT count(*) FROM samples WHERE g=? AND detail=1")?
            .query_row([id], |r| r.get(0))?;
        let mut stmt = self.db.prepare_cached(
            "SELECT value FROM samples WHERE g=? AND detail=1 ORDER BY rowid LIMIT ?",
        )?;
        let values = stmt
            .query_map((id, TERMINAL_SAMPLE_LIMIT), |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok((count, values))
    }
    pub(crate) fn for_each(&self, mut visit: impl FnMut(Value) -> Result<()>) -> Result<()> {
        self.visit(None, None, false, |f| {
            visit(finding_json(f))?;
            Ok(true)
        })
    }

    pub(crate) fn matching(&self, rule: Option<&str>, status: Option<&str>) -> Result<usize> {
        Ok(self.db.query_row(
            "SELECT count(*) FROM reps WHERE (?1 IS NULL OR rule=?1)
            AND (?2 IS NULL OR status=?2) AND (?3 IS NULL OR selected)",
            params![rule, status, self.filter],
            |r| r.get(0),
        )?)
    }
}

fn decorate(rule: &mut Value) {
    let definition = crate::engine::rule_definition(s(rule, "ruleId"));
    if rule.get("ruleName").is_none() {
        rule["ruleName"] = Value::String(definition.map(|r| r.name.clone()).unwrap_or_default());
    }
    if rule.get("ruleDescription").is_none() {
        rule["ruleDescription"] = Value::String(
            definition
                .map(|r| r.description.clone())
                .unwrap_or_default(),
        );
    }
}

fn observations<E>(
    cid: &str,
    row: &Value,
    mut emit: impl FnMut(String, &Value, &str, Option<u64>) -> Result<(), E>,
) -> Result<(), E> {
    let st = status(row);
    if st == "pass" || row.pointer("/overridden/priority").and_then(Value::as_str) == Some("ignore")
    {
        return Ok(());
    }
    let mut group = |example: &Value, st: &str, scope| {
        let mut key = format!(
            "{cid}:{}:{st}:{}",
            s(example, "ruleId"),
            normalize_message(s(example, "message"))
        );
        if let Some(role) = example["scoringRole"].as_str() {
            key.push(':');
            key.push_str(role);
        }
        emit(key, example, st, scope)
    };
    let aggregated = row["affectedPages"].as_u64();
    let scope = aggregated.and_then(|total| match st {
        "fail" => row["failedPages"].as_u64(),
        "warn" => row["warningPages"].as_u64().or(Some(total)),
        _ => Some(total),
    });
    group(row, st, scope)?;
    if aggregated.is_some() && st == "fail" {
        let warning = array(row, "samplePages")
            .iter()
            .find(|sample| sample["status"] == "warn");
        let warned = row["warningPages"].as_u64();
        if warning.is_some() || warned.is_some_and(|count| count > 0) {
            let mut example = row.clone();
            example["status"] = "warn".into();
            example["message"] = warning
                .and_then(|sample| sample["message"].as_str())
                .unwrap_or("The saved report records warnings for this rule.")
                .into();
            example["details"] = warning
                .map(|sample| {
                    let mut details = sample["details"].as_object().cloned().unwrap_or_default();
                    if let Some(page) = sample["pageUrl"].as_str() {
                        details.insert("pageUrl".into(), page.into());
                    }
                    Value::Object(details)
                })
                .unwrap_or(Value::Null);
            group(&example, "warn", warned)?;
        }
    }
    Ok(())
}

fn pages<E>(
    row: &Value,
    st: &str,
    mut emit: impl FnMut(&str, bool) -> Result<(), E>,
) -> Result<(), E> {
    let aggregated = row["affectedPages"].is_u64();
    if let Some(page) = row
        .pointer("/details/pageUrl")
        .or_else(|| row.pointer("/details/url"))
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http"))
    {
        emit(page, !aggregated)?
    }
    for sample in array(row, "samplePages") {
        let page = s(sample, "pageUrl");
        if !page.is_empty() && (!aggregated || s(sample, "status") == st) {
            emit(page, false)?
        }
    }
    Ok(())
}

// The public infallible transformation takes and returns owned collections.
// Production readers use the same observation and page semantics above.
pub(super) fn owned(result: &Value) -> Vec<Value> {
    use std::convert::Infallible;
    let mut indices = HashMap::new();
    let mut output = Vec::new();
    let mut members = Vec::<serde_json::Map<String, Value>>::new();
    for category in array(result, "categoryResults") {
        let cid = s(category, "categoryId");
        let first = output.len();
        let mut measured = HashMap::new();
        for row in array(category, "results") {
            if status(row) != "not-measured" {
                *measured.entry(s(row, "ruleId")).or_insert(0u64) += 1;
            }
            let Ok(()) = observations(cid, row, |key, example, st, scope| {
                let i = *indices.entry(key).or_insert_with(|| {
                    let mut rule = example.clone();
                    decorate(&mut rule);
                    output.push(Finding {
                        ordinal: 0,
                        priority: finding_priority(&rule, scoring_impacts(result)),
                        rule,
                        category: cid.into(),
                        status: st.into(),
                        pages: vec![],
                        unique_pages: 0,
                        page_count: scope.unwrap_or(0),
                        unknown_scope: example["affectedPages"].is_u64() && scope.is_none(),
                        measured_pages: 0,
                    });
                    members.push(Default::default());
                    output.len() - 1
                });
                pages(example, st, |page, count| {
                    if members[i].insert(page.into(), Value::Null).is_none() && count {
                        output[i].page_count += 1;
                    }
                    Ok::<_, Infallible>(())
                })
            });
        }
        for f in &mut output[first..] {
            f.measured_pages = f.rule["measuredPages"]
                .as_u64()
                .unwrap_or_else(|| measured.get(f.id()).copied().unwrap_or(0));
        }
    }
    for (f, urls) in output.iter_mut().zip(members) {
        f.pages = urls.into_iter().map(|(k, _)| k).collect();
    }
    output.sort_by(|a, b| {
        severity(&a.status)
            .cmp(&severity(&b.status))
            .then_with(|| b.priority.total_cmp(&a.priority))
            .then_with(|| b.page_count.cmp(&a.page_count))
            .then_with(|| a.id().cmp(b.id()))
    });
    output.into_iter().map(finding_json).collect()
}
