use super::*;
use rusqlite::OptionalExtension;
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn words(input: &str) -> impl Iterator<Item = String> + '_ {
    input.unicode_words().map(str::to_lowercase)
}

pub(super) fn phrases(
    source: &Source<'_>,
    selection: &InventoryQuery<'_>,
    filters: &Filters<'_>,
) -> Result<Insights> {
    let db = crate::resource::scratch()?;
    db.execute_batch("CREATE TABLE samples(url TEXT PRIMARY KEY);
        CREATE TABLE grams(phrase TEXT,page INTEGER,hits INTEGER,PRIMARY KEY(phrase,page)) WITHOUT ROWID;")?;
    let mut population = 0;
    let mut members = 0;
    let mut limited = 0;
    let mut count = 0;
    {
        let mut add = db.prepare("INSERT INTO samples(url) VALUES(?)")?;
        let mut insert = db.prepare(
            "INSERT INTO grams VALUES(?,?,1) ON CONFLICT(phrase,page) DO UPDATE SET hits=hits+1",
        )?;
        let mut seen = db.prepare("SELECT rowid FROM samples WHERE url=?")?;
        let mut observe = |page: i64, s: &str| -> Result<()> {
            let mut window = Vec::with_capacity(filters.n);
            for word in words(s) {
                window.push(word);
                if window.len() == filters.n {
                    count += 1;
                    ensure!(
                        count <= 2_000_000,
                        "Phrase limit exceeded. Select fewer URLs."
                    );
                    insert.execute(params![window.join(" "), page])?;
                    window.remove(0);
                }
            }
            Ok(())
        };
        source.visit("rows", |row| {
            population += 1;
            if !selection.matches(row) {
                return Ok(());
            }
            members += 1;
            let url = text(row, "url");
            let sample = &row["analysisText"];
            match filters.source {
                "anchors" => {
                    if row["internalOutlinkCount"].is_number() {
                        add.execute([url])?;
                    }
                }
                "headings" => {
                    if let Some(items) = sample["headings"].as_array() {
                        add.execute([url])?;
                        limited += usize::from(sample["headingsLimited"] == true);
                        for heading in items.iter().filter_map(Value::as_str) {
                            observe(db.last_insert_rowid(), heading)?;
                        }
                    }
                }
                key => {
                    let value = if key == "title" {
                        &row[key]
                    } else {
                        &sample[key]
                    };
                    if let Some(s) = value.as_str() {
                        add.execute([url])?;
                        limited += usize::from(if key == "title" {
                            s.chars().count() >= 300
                        } else {
                            sample["bodyLimited"] == true
                        });
                        observe(db.last_insert_rowid(), s)?;
                    }
                }
            }
            Ok(())
        })?;
        if filters.source == "anchors" {
            source.visit("links", |link| {
                let url = text(link, "sourceUrl");
                if link["external"] != true
                    && let Some(id) = seen.query_row([url], |r| r.get(0)).optional()?
                {
                    observe(id, text(link, "anchor"))?;
                }
                Ok(())
            })?;
        }
    }
    let measured: usize = db.query_row("SELECT count(*) FROM samples", [], |r| r.get(0))?;
    let with_phrases: usize =
        db.query_row("SELECT count(DISTINCT page) FROM grams", [], |r| r.get(0))?;
    Ok(Insights {
        db,
        budget: source.budget(),
        columns: &["Phrase", "Occurrences", "URLs"],
        sql: "SELECT json_array(phrase,sum(hits),count(*)) FROM grams GROUP BY phrase ORDER BY sum(hits) DESC,phrase",
        coverage: json!({"population":population,"members":members,"measured":measured,"missing":members-measured,"zero":measured-with_phrases,"limited":limited,"source":filters.source,"n":filters.n}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_keep_source_boundaries_missing_and_empty_separate() -> Result<()> {
        let data = json!({"rows":[{"url":"https://s.test/a","internalOutlinkCount":1,"analysisText":{"headings":["Red blue","RED blue"]}},{"url":"https://s.test/b","analysisText":{"headings":[]}},{"url":"https://s.test/c"}],
            "links":[{"sourceUrl":"https://s.test/a","anchor":"سلام دنیا"},{"sourceUrl":"https://s.test/a","anchor":"Red blue","external":true}]});
        let source = Source::borrowed(&data).unwrap();
        let query = InventoryQuery::parse(|_| None)?;
        let build = |name| {
            phrases(
                &source,
                &query,
                &Filters::parse("phrases", |k| (k == "textSource").then_some(name))?,
            )?
            .page(0, 10)
        };
        let result = build("headings")?;
        assert_eq!(result["rows"], json!([["red blue", 2, 1]]));
        assert_eq!(result["coverage"]["missing"], 1);
        assert_eq!(result["coverage"]["zero"], 1);
        assert_eq!(build("anchors")?["rows"], json!([["سلام دنیا", 1, 1]]));
        assert!(Filters::parse("phrases", |k| (k == "n").then_some("6")).is_err());
        Ok(())
    }
}
