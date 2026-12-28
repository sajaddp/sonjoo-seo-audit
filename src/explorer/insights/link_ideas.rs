//! Match short destination phrases in saved text, then remove observed links.
use super::*;
use crate::url_filter::{UrlFilter, UrlFilterOptions};
use std::collections::{HashMap, HashSet};
use unicode_segmentation::UnicodeSegmentation;

const MAX_WORDS: usize = 6;
const LIMIT: &str = "Too many link candidates. Narrow the URL selection.";

fn phrase(raw: &str) -> Option<String> {
    let words: Vec<_> = raw.unicode_words().take(MAX_WORDS + 1).collect();
    let key = words.join(" ").to_lowercase();
    (words.len() <= MAX_WORDS && (4..=160).contains(&key.len())).then_some(key)
}

pub(super) fn analyze(
    source: &Source<'_>,
    selection: &InventoryQuery<'_>,
    filters: &Filters<'_>,
) -> Result<Insights> {
    let budget = source.budget();
    let _lease = budget.acquire("link phrases", 32 * 1024 * 1024)?;
    let db = crate::resource::scratch()?;
    db.execute_batch(
        "CREATE TABLE ideas(src TEXT,dst TEXT,anchor TEXT,passage TEXT,evidence TEXT,
        words INTEGER,partial INTEGER,scope TEXT,PRIMARY KEY(src,dst)) WITHOUT ROWID;
         CREATE INDEX ranked ON ideas((evidence='Search Console') DESC,words DESC,src,dst);",
    )?;
    let check = || {
        ensure!(!(filters.cancelled)(), "Link analysis cancelled.");
        Ok::<_, anyhow::Error>(())
    };
    let complete = source.header["coverage"]["completeLinks"] == true
        && source.header["coverage"]["anchorScope"] == "http-links";
    let scope = if complete {
        "Recorded links only"
    } else {
        "Incomplete links"
    };
    let options: Option<UrlFilterOptions> =
        serde_json::from_value(source.run["crawlFilters"].clone())?;
    let normalized = |url: &str| {
        options
            .as_ref()
            .map(|opts| UrlFilter::normalize_with_options(url, opts))
    };
    let mut population = 0usize;
    let mut members = 0usize;
    let mut destinations = HashMap::new();
    let mut phrases = HashMap::<String, Vec<(usize, &'static str)>>::new();
    let mut urls = Vec::new();
    let mut origins = Vec::new();
    source.visit("rows", |row| {
        check()?;
        population += 1;
        if !selection.matches(row) {
            return Ok(());
        }
        members += 1;
        let url = text(row, "url");
        if row["indexability"] != "indexable" || url.is_empty() || destinations.contains_key(url) {
            return Ok(());
        }
        ensure!(urls.len() < 10_000, "{LIMIT}");
        let Ok(parsed) = url::Url::parse(url) else {
            return Ok(());
        };
        let id = urls.len();
        let address = std::rc::Rc::<str>::from(url);
        origins.push(parsed.origin());
        urls.push(address.clone());
        destinations.insert(address, id);
        let title = text(row, "title").split(" | ").next().unwrap_or_default();
        if let Some(key) = phrase(title) {
            phrases.entry(key).or_default().push((id, "Title"));
        }
        for item in super::super::rows(&row["analysisText"]["topics"]["results"])
            .iter()
            .take(2)
        {
            if let Some(key) = phrase(text(item, "phrase")) {
                phrases.entry(key).or_default().push((id, "Keyphrase"));
            }
        }
        Ok(())
    })?;
    let mut queries = 0usize;
    if let Some(observations) = filters.queries["byQuery"].as_object() {
        for (query, targets) in observations {
            check()?;
            let Some(key) = phrase(query) else { continue };
            for url in targets.as_object().into_iter().flat_map(|map| map.keys()) {
                let target = destinations
                    .get(url.as_str())
                    .or_else(|| normalized(url).and_then(|key| destinations.get(key.as_str())));
                if let Some(&id) = target {
                    ensure!(queries < 20_000, "{LIMIT}");
                    phrases
                        .entry(key.clone())
                        .or_default()
                        .push((id, "Search Console"));
                    queries += 1;
                }
            }
        }
    }
    let mut missing = 0usize;
    let mut measured = 0usize;
    let mut attempts = 0usize;
    let mut insert = db.prepare(
        "INSERT INTO ideas VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(src,dst) DO UPDATE SET anchor=excluded.anchor,passage=excluded.passage,
         evidence=excluded.evidence,words=excluded.words
         WHERE (excluded.evidence='Search Console',excluded.words) >
               (ideas.evidence='Search Console',ideas.words)",
    )?;
    source.visit("rows", |row| {
        check()?;
        let src = text(row, "url");
        let Some(&from) = destinations.get(src) else {
            return Ok(());
        };
        let sample = &row["analysisText"];
        let body = text(sample, "body");
        if sample["bodyMethod"] != "visible-blocks" || body.trim().is_empty() {
            missing += 1;
            return Ok(());
        }
        measured += 1;
        let words: Vec<_> = body.unicode_word_indices().collect();
        let mut seen = HashSet::new();
        let mut key = String::new();
        for (i, &(start, _)) in words.iter().enumerate() {
            key.clear();
            for (j, &(pos, word)) in words[i..].iter().take(MAX_WORDS).enumerate() {
                if pos + word.len() - start > 160 {
                    break;
                }
                if j > 0 {
                    let (prev, last) = words[i + j - 1];
                    let gap = &body[prev + last.len()..pos];
                    if !gap.chars().all(|c| matches!(c, ' ' | '-' | '\u{a0}')) {
                        break;
                    }
                    key.push(' ');
                }
                key.extend(word.chars().flat_map(char::to_lowercase));
                if key.len() > 160 {
                    break;
                }
                let Some(targets) = phrases.get(&key) else {
                    continue;
                };
                if !seen.insert(key.clone()) {
                    continue;
                }
                let end = pos + word.len();
                let left = body.ceil_char_boundary(start.saturating_sub(80));
                let right = body.floor_char_boundary((end + 80).min(body.len()));
                let mut passage = body[left..right].to_owned();
                if left > 0 {
                    passage.insert(0, '…');
                }
                if right < body.len() {
                    passage.push('…');
                }
                for &(id, evidence) in targets {
                    attempts += 1;
                    ensure!(attempts <= 100_000, "{LIMIT}");
                    check()?;
                    let dst: &str = &urls[id];
                    if from == id || origins[from] != origins[id] {
                        continue;
                    }
                    insert.execute(params![
                        src,
                        dst,
                        &body[start..end],
                        passage,
                        evidence,
                        j + 1,
                        sample["bodyLimited"] != false,
                        scope
                    ])?;
                }
            }
        }
        Ok(())
    })?;
    drop(insert);
    let mut remove = db.prepare("DELETE FROM ideas WHERE src=? AND dst=?")?;
    source.visit("links", |edge| {
        check()?;
        let src = text(edge, "sourceUrl");
        remove.execute([src, text(edge, "targetUrl")])?;
        if let Some(url) = edge["destination"]["final"].as_str() {
            remove.execute([src, url])?;
            if let Some(key) = normalized(url) {
                remove.execute([src, &key])?;
            }
        }
        Ok(())
    })?;
    drop(remove);
    check()?;

    Ok(Insights {
        db,
        budget,
        columns: &[
            "Source URL",
            "Destination",
            "Anchor",
            "Passage",
            "Evidence",
            "Words",
            "Text",
            "Link evidence",
        ],
        sql: "SELECT json_array(src,dst,anchor,passage,evidence,words,
            CASE WHEN partial THEN 'Partial' ELSE 'Saved' END,scope)
            FROM ideas ORDER BY evidence='Search Console' DESC,words DESC,src,dst",
        coverage: json!({"population":population,"members":members,"measured":measured,
            "missing":missing,"queries":queries,"incompleteLinks":!complete,
            "queryData":filters.queries["byQuery"].is_object(),
            "queryLimited":filters.queries["truncated"] == true}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses_known_links_and_ranks_observed_queries_first() -> Result<()> {
        let a = "https://s.test/a";
        let b = "https://s.test/b";
        let c = "https://s.test/c";
        let d = "https://s.test/d";
        let index = json!({
            "rows":[
                {"url":a,"title":"Source page","indexability":"indexable",
                 "analysisText":{"bodyMethod":"visible-blocks","bodyLimited":false,
                     "body":"Source page. Deep. Links. Deep links, deep links. Page speed. Speed check. Already linked. Hidden page."}},
                {"url":b,"title":"Deep links","indexability":"indexable"},
                {"url":c,"title":"Page speed","indexability":"indexable"},
                {"url":d,"title":"Already linked","indexability":"indexable"},
                {"url":"https://s.test/e","title":"Hidden page","indexability":"noindex"},
                {"url":"https://other.test/x","title":"Deep links","indexability":"indexable"}
            ],
            "links":[{"sourceUrl":a,"targetUrl":d,"linkType":"nofollow"}]
        });
        let mut source = Source::borrowed(&index).unwrap();
        source.run = json!({"crawlFilters":{}});
        let selection = InventoryQuery::parse(|_| None)?;
        let mut filters = Filters::parse("link-ideas", |_| None)?;
        let report = analyze(&source, &selection, &filters)?.page(0, 10)?;
        assert_eq!(report["total"], 2);
        assert_eq!(report["rows"][0][1], b);
        assert_eq!(report["coverage"]["missing"], 4);
        assert_eq!(report["coverage"]["incompleteLinks"], true);
        assert_eq!(report["rows"][0][2], "Deep links");
        filters.queries = json!({"byQuery":{"speed check":{
            "https://s.test/c?utm_source=nav":{"impressions":2}}},"truncated":true});
        let ranked = analyze(&source, &selection, &filters)?;
        let page = ranked.page(0, 10)?;
        assert_eq!(page["total"], 2);
        assert_eq!(page["coverage"]["queryLimited"], true);
        assert_eq!(page["rows"][0][1], c);
        assert_eq!(page["rows"][0][2], "Speed check");
        assert_eq!(page["rows"][0][4], "Search Console");
        assert_eq!(page, analyze(&source, &selection, &filters)?.page(0, 10)?);
        let mut csv = Vec::new();
        ranked.csv(&mut csv)?;
        assert!(String::from_utf8(csv)?.contains("Search Console"));
        assert!(ranked.csv_until(Vec::new(), &|| true).is_err());
        let mut redirected = index.clone();
        redirected["links"][0] = json!({"sourceUrl":a,"targetUrl":"https://s.test/old",
            "destination":{"final":"https://s.test/d?utm_source=nav"}});
        let mut other = Source::borrowed(&redirected).unwrap();
        other.run = source.run.clone();
        assert_eq!(page, analyze(&other, &selection, &filters)?.page(0, 10)?);
        filters.cancelled = &|| true;
        assert!(analyze(&source, &selection, &filters).is_err());
        Ok(())
    }
}
