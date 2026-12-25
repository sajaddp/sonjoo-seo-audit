//! Project one selection in a single model space, one page at a time.
mod sentence;
use super::*;
use anyhow::Context;
use rusqlite::OptionalExtension;
pub(super) use sentence::analyze as sentences;

fn unit(mut v: Vec<f64>) -> Option<Vec<f64>> {
    let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if norm == 0. || !norm.is_finite() {
        return None;
    }
    for x in &mut v {
        *x /= norm;
    }
    Some(v)
}
fn cosine(x: &[f64], y: &[f64]) -> f64 {
    x.iter()
        .zip(y)
        .map(|(a, b)| a * b)
        .sum::<f64>()
        .clamp(-1., 1.)
}

pub(super) fn analyze(
    source: &Source<'_>,
    selection: &InventoryQuery<'_>,
    filters: &Filters<'_>,
    model: &Connection,
) -> Result<Insights> {
    let (id, languages, dims): (String, String, usize) =
        model.query_row("SELECT sha256,languages,dims FROM model", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    ensure!((1..=512).contains(&dims), "Invalid model dimension");
    let mut lookup = model.prepare("SELECT vec FROM vectors WHERE word=?")?;
    let mut tokens = 0;
    let model = Model {
        id: &id,
        languages: &languages,
        dims,
        space: format!("word-v1:{id}:{dims}"),
        preprocessing: "Lowercase Unicode words, sum of matched word vectors, L2",
    };
    project(source, selection, filters, model, |body| {
        let mut sum = vec![0.; dims];
        let (mut matched, mut total) = (0, 0);
        let mut passages = Vec::new();
        for chunk in body.split_whitespace().collect::<Vec<_>>().chunks(40) {
            ensure!(!(filters.cancelled)(), "Analysis cancelled.");
            let excerpt = chunk.join(" ");
            let mut part = vec![0.; dims];
            for word in content::words(&excerpt) {
                total += 1;
                tokens += 1;
                ensure!(
                    tokens <= 2_000_000,
                    "Local embedding limit exceeded. Narrow the selection."
                );
                if let Some(bytes) = lookup
                    .query_row([word], |r| r.get::<_, Vec<u8>>(0))
                    .optional()?
                {
                    ensure!(bytes.len() == dims * 4, "Invalid vector length");
                    for (x, b) in part.iter_mut().zip(bytes.as_chunks::<4>().0) {
                        *x += f32::from_le_bytes(*b) as f64;
                    }
                    matched += 1;
                }
            }
            for (x, p) in sum.iter_mut().zip(&part) {
                *x += p;
            }
            if let Some(v) = unit(part) {
                passages.push((excerpt, v));
            }
        }
        let Some(v) = unit(sum) else { return Ok(None) };
        let excerpt = passages
            .iter()
            .max_by(|a, b| cosine(&a.1, &v).total_cmp(&cosine(&b.1, &v)))
            .context("No representative passage")?
            .0
            .chars()
            .take(240)
            .collect::<String>();
        Ok(Some(Embedding {
            vector: v,
            excerpt,
            used: matched,
            total,
        }))
    })
}

struct Model<'a> {
    id: &'a str,
    languages: &'a str,
    dims: usize,
    space: String,
    preprocessing: &'static str,
}

#[derive(serde::Deserialize)]
struct Embedding {
    vector: Vec<f64>,
    excerpt: String,
    used: usize,
    total: usize,
}

fn project(
    source: &Source<'_>,
    selection: &InventoryQuery<'_>,
    filters: &Filters<'_>,
    model: Model<'_>,
    mut embed: impl FnMut(&str) -> Result<Option<Embedding>>,
) -> Result<Insights> {
    let Model {
        id,
        languages,
        dims,
        space,
        preprocessing,
    } = model;
    ensure!(
        filters.space.is_none_or(|s| s == space),
        "The embedding model changed. Analyze the selection again."
    );
    let sentence = filters.method == "sentence";
    let mut truncated = 0;
    let db = crate::resource::scratch()?;
    db.execute_batch("CREATE TABLE pages(url TEXT PRIMARY KEY, vec TEXT, excerpt TEXT, lang TEXT, matched INTEGER, tokens INTEGER) WITHOUT ROWID;
        CREATE TABLE topics(url TEXT PRIMARY KEY, topic INTEGER, focus REAL, comparison REAL, state TEXT) WITHOUT ROWID;")?;
    let (mut population, mut members, mut missing, mut unsupported, mut measured, mut limited) =
        (0, 0, 0, 0, 0, 0);
    let mut center = vec![0.; dims];
    let mut reference = None;
    source.visit("rows", |row| {
        ensure!(!(filters.cancelled)(), "Analysis cancelled.");
        population += 1;
        if !selection.matches(row) {
            return Ok(());
        }
        members += 1;
        let url = text(row, "url");
        let is_reference = filters.reference == Some(url);
        let sample = &row["analysisText"];
        let Some(body) = sample["body"].as_str().filter(|s| !s.trim().is_empty()) else {
            ensure!(
                !is_reference,
                "The reference URL has no saved body text. Enable text capture and crawl again."
            );
            missing += 1;
            return Ok(());
        };
        limited += i32::from(sample["bodyLimited"] == true);
        let lang = text(sample, "lang").split('-').next().unwrap_or_default();
        if !languages
            .split(',')
            .any(|tag| tag.eq_ignore_ascii_case(lang))
        {
            ensure!(
                !is_reference,
                "The reference URL has an unknown or unsupported language for this model."
            );
            unsupported += 1;
            return Ok(());
        }
        ensure!(body.len() <= 16384, "Body sample exceeds 16 KiB.");
        let Some(Embedding {
            vector,
            excerpt,
            used: matched,
            total,
        }) = embed(body)?
        else {
            ensure!(
                !is_reference,
                "The reference text produced no usable vector. Choose another URL."
            );
            return Ok(());
        };
        ensure!(
            vector.len() == dims && matched <= total && matched > 0,
            "Invalid local embedding."
        );
        let v = unit(vector).context("Invalid local vector norm.")?;
        truncated += usize::from(sentence && matched < total);
        measured += 1;
        for (x, y) in center.iter_mut().zip(&v) {
            *x += y;
        }
        if is_reference {
            reference = Some(v.clone());
        }
        db.execute(
            "INSERT INTO pages VALUES(?,?,?,?,?,?)",
            params![
                url,
                serde_json::to_string(&v)?,
                excerpt,
                lang,
                matched,
                total
            ],
        )?;
        Ok(())
    })?;
    ensure!(
        filters.reference.is_none() || reference.is_some(),
        "The reference URL is outside this selection. Choose a URL from the filtered list."
    );
    let center = unit(center).filter(|_| measured > 1);
    // Deterministic greedy clusters in URL order. No pairwise page matrix.
    let mut seeds: Vec<Vec<f64>> = Vec::new();
    {
        let mut query = db.prepare("SELECT url,vec FROM pages ORDER BY url")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            ensure!(!(filters.cancelled)(), "Analysis cancelled.");
            let v: Vec<f64> = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
            let closest = seeds
                .iter()
                .enumerate()
                .map(|(i, s)| (i, cosine(s, &v)))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            let topic =
                if let Some((i, _)) = closest.filter(|(_, score)| *score >= filters.threshold) {
                    i + 1
                } else {
                    ensure!(
                        seeds.len() < 64,
                        "Over 64 topics. Narrow the selection or lower the threshold."
                    );
                    seeds.push(v.clone());
                    seeds.len()
                };
            let focus = center.as_ref().map(|c| cosine(c, &v));
            let comparison = reference.as_ref().map(|r| cosine(r, &v));
            let state = match focus {
                None => "unavailable",
                Some(x) if x < filters.threshold => "below threshold",
                _ => "within threshold",
            };
            db.execute(
                "INSERT INTO topics VALUES(?,?,?,?,?)",
                params![row.get_ref(0)?.as_str()?, topic, focus, comparison, state],
            )?;
        }
    }
    let sizes = db
        .prepare("SELECT topic,count(*) FROM topics GROUP BY topic ORDER BY topic")?
        .query_map([], |r| Ok([r.get::<_, usize>(0)?, r.get::<_, usize>(1)?]))?
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(topic) = filters.topic {
        db.execute("DELETE FROM topics WHERE topic<>?", [topic])?;
    }
    let columns = if sentence {
        &[
            "URL",
            "Topic",
            "Focus cosine",
            "Focus",
            "Reference cosine",
            "Language",
            "Tokens used",
            "Total tokens",
            "Passage",
        ]
    } else {
        &[
            "URL",
            "Topic",
            "Focus cosine",
            "Focus",
            "Reference cosine",
            "Language",
            "Matched",
            "Words",
            "Passage",
        ]
    };
    Ok(Insights {
        db,
        budget:source.budget(),
        columns,
        sql:"SELECT json_array(url,topic,coalesce(round(focus,5),'—'),state,coalesce(round(comparison,5),'—'),lang,matched,tokens,excerpt)
          FROM topics JOIN pages USING(url) ORDER BY comparison DESC,topic,url",
        coverage:json!({
            "method":filters.method, "space":space, "preprocessing":preprocessing,
            "truncated":truncated, "clusters":sizes, "model":id, "languages":languages,
            "threshold":filters.threshold, "reference":filters.reference,
            "population":population, "members":members, "missing":missing, "limited":limited,
            "unsupported":unsupported, "measured":measured, "unmatched":members-missing-unsupported-measured
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sentence_projection_checks_space_coverage_and_cancellation() -> Result<()> {
        let data = json!({"rows":[
            {"url":"a","analysisText":{"lang":"fa-IR","body":"هوای سرد","bodyLimited":true}},
            {"url":"b","analysisText":{"lang":"en","body":"cold weather"}},
            {"url":"c","analysisText":{"lang":"it","body":"freddo"}},
            {"url":"d","analysisText":{"lang":"en","body":" "}}
        ]});
        let source = Source::borrowed(&data).unwrap();
        let selection = InventoryQuery::parse(|_| None)?;
        let model = || Model {
            id: "fixture",
            space: "sentence-v1".into(),
            languages: "fa,en",
            dims: 2,
            preprocessing: "test",
        };
        let mut filters = Filters::parse("semantic", |key| match key {
            "embedding" => Some("sentence"),
            "reference" => Some("a"),
            _ => None,
        })?;
        let results = project(&source, &selection, &filters, model(), |body| {
            Ok(Some(Embedding {
                vector: vec![0., 2.],
                excerpt: body.to_owned(),
                used: 2,
                total: if body.starts_with("cold") { 3 } else { 2 },
            }))
        })?
        .page(0, 10)?;
        assert_eq!(results["coverage"]["clusters"], json!([[1, 2]]));
        assert_eq!(results["rows"][1][4], 1.);
        for key in ["missing", "unsupported", "limited", "truncated"] {
            assert_eq!(results["coverage"][key], 1);
        }
        for (reference, reason) in [
            ("c", "unsupported language"),
            ("d", "no saved body"),
            ("outside", "outside this selection"),
        ] {
            filters.reference = Some(reference);
            let error = project(&source, &selection, &filters, model(), |_| Ok(None))
                .err()
                .unwrap();
            assert!(error.to_string().contains(reason));
        }
        filters.space = Some("word-v1");
        assert!(project(&source, &selection, &filters, model(), |_| unreachable!()).is_err());
        filters.space = None;
        filters.cancelled = &|| true;
        assert!(project(&source, &selection, &filters, model(), |_| unreachable!()).is_err());
        Ok(())
    }

    #[test]
    fn local_embeddings_group_synonyms_and_expose_language_gaps() -> Result<()> {
        let model = crate::resource::scratch()?;
        model.execute_batch("CREATE TABLE model AS SELECT 'fixture' sha256,'en' languages,2 dims;
            CREATE TABLE vectors(word TEXT,vec BLOB);
            INSERT INTO vectors VALUES('boat',x'0000803f00000000'),('ship',x'0000803f00000000'),('cake',x'000000000000803f');")?;
        let data = json!({"rows":[{"url":"a","analysisText":{"lang":"en","body":"ship"}},
            {"url":"b","analysisText":{"lang":"en-US","body":"boat"}},{"url":"c","analysisText":{"lang":"en","body":"cake"}},
            {"url":"d","analysisText":{"lang":"fa","body":"boat"}},{"url":"e"},{"url":"f","analysisText":{"lang":"en","body":"unknown"}}]});
        let source = Source::borrowed(&data).unwrap();
        let filters = Filters::parse("semantic", |key| (key == "reference").then_some("b"))?;
        let data =
            analyze(&source, &InventoryQuery::parse(|_| None)?, &filters, &model)?.page(0, 10)?;
        assert_eq!(data["rows"][0][4], 1.);
        assert_eq!(data["rows"][1][1], 1);
        assert_eq!(data["rows"][2][1], 2);
        assert_eq!(data["rows"][2][3], "below threshold");
        for key in ["missing", "unsupported", "unmatched"] {
            assert_eq!(data["coverage"][key], 1);
        }
        Ok(())
    }
}
