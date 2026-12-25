//! Local proofreading hints on explicitly retained text. Never emit audit findings.
use super::*;
use crate::context::fold_text;
use std::collections::HashSet;
use unicode_segmentation::UnicodeSegmentation;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_HINTS: usize = 5000;

fn spelling(lang: &str, word: &str) -> Option<&'static str> {
    Some(match (lang, word) {
        ("en", "teh") => "the",
        ("en", "recieve") => "receive",
        ("en", "seperate") => "separate",
        ("en", "definately") => "definitely",
        ("en", "occured") => "occurred",
        ("en", "sucess") => "success",
        ("en", "adress") => "address",
        ("en", "accomodation") => "accommodation",
        ("en", "wierd") => "weird",
        ("en", "langauge") => "language",
        ("pt", "voçe" | "vçê") => "você",
        ("pt", "excessão") => "exceção",
        ("pt", "concerteza") => "com certeza",
        ("pt", "derrepente") => "de repente",
        ("pt", "previlégio") => "privilégio",
        ("pt", "benvindo") => "bem-vindo",
        ("pt", "analizar") => "analisar",
        ("pt", "nescessário") => "necessário",
        ("fa", "مسعول") => "مسئول",
        ("fa", "توجیح") => "توجیه",
        ("fa", "ذخیرهسازی") => "ذخیره‌سازی",
        ("fa", "راجب") => "راجع به",
        ("fa", "ذغال") => "زغال",
        ("fa", "حتمن") => "حتماً",
        ("fa", "لطفن") => "لطفاً",
        ("fa", "میباشد") => "می‌باشد",
        ("fa", "میشود") => "می‌شود",
        ("fa", "میکند") => "می‌کند",
        _ => return None,
    })
}

fn agreement(lang: &str, left: &str, right: &str) -> Option<&'static str> {
    Some(match (lang, left, right) {
        ("en", "they" | "we" | "you", "is") => "are",
        ("en", "he" | "she" | "it", "are") => "is",
        ("en", "i", "is" | "are") => "am",
        ("en", "he" | "she" | "it", "have") => "has",
        ("en", "they" | "we" | "you" | "i", "has") => "have",
        ("en", "he" | "she" | "it", "do") => "does",
        ("pt", "nós", "é" | "são") => "somos",
        ("pt", "eles" | "elas" | "vocês", "é") => "são",
        ("pt", "eu", "é" | "somos") => "sou",
        ("pt", "ele" | "ela" | "você", "são") => "é",
        ("pt", "nós", "tem") => "temos",
        ("fa", "من", "هستیم" | "هستند" | "هستید") => "هستم",
        ("fa", "ما", "هستم" | "هستند" | "هستید") => "هستیم",
        ("fa", "آنها" | "آن‌ها", "هستم" | "هستیم") => "هستند",
        ("fa", "شما", "هستم" | "هستیم") => "هستید",
        ("fa", "من", "داریم" | "دارند") => "دارم",
        ("fa", "ما", "دارم" | "دارند") => "داریم",
        _ => return None,
    })
}

pub(super) fn analyze(
    source: &Source<'_>,
    selection: &InventoryQuery<'_>,
    filters: &Filters<'_>,
) -> Result<Insights> {
    ensure!(
        matches!(filters.source, "body" | "headings"),
        "Choose body text or headings."
    );
    let exceptions: HashSet<_> = filters
        .terms
        .split(',')
        .map(|s| fold_text(s.trim()))
        .filter(|s| !s.is_empty())
        .collect();
    ensure!(
        exceptions.len() <= 50
            && exceptions
                .iter()
                .all(|s| s.unicode_words().eq([s.as_str()])),
        "Enter up to 50 individual words separated by commas."
    );
    let db = crate::resource::scratch()?;
    db.execute_batch("CREATE TABLE review(url TEXT, lang TEXT, kind TEXT, original TEXT, suggestion TEXT, excerpt TEXT)")?;
    let (
        mut population,
        mut members,
        mut missing,
        mut unsupported,
        mut limited,
        mut mixed,
        mut no_words,
        mut earlier,
        mut hints,
        mut bytes,
    ) = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    let mut add = db.prepare("INSERT INTO review VALUES(?,?,?,?,?,?)")?;
    source.visit("rows", |row| {
        ensure!(!(filters.cancelled)(), "Review cancelled.");
        population += 1;
        if !selection.matches(row) {
            return Ok(());
        }
        members += 1;
        ensure!(
            members <= 1000,
            "Select up to 1,000 URLs for editorial review."
        );
        let sample = &row["analysisText"];
        let headings = filters.source == "headings";
        let parts: Vec<_> = if headings {
            sample["headings"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .take(64)
                .collect()
        } else {
            sample["body"].as_str().into_iter().collect()
        };
        if !parts.iter().any(|s| !s.trim().is_empty()) {
            missing += 1;
            return Ok(());
        }
        let language = text(sample, "lang")
            .split('-')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let lang = language.as_str();
        if !matches!(lang, "en" | "pt" | "fa") {
            unsupported += 1;
            return Ok(());
        }
        limited += usize::from(
            sample[if headings {
                "headingsLimited"
            } else {
                "bodyLimited"
            }] == true,
        );
        earlier += usize::from(sample["bodyMethod"] != "visible-blocks");
        let mut other_script = false;
        let mut usable = false;
        for part in parts {
            bytes += part.len();
            ensure!(
                bytes <= MAX_BYTES,
                "Text exceeds 2 MiB. Narrow the selection."
            );
            let mut last = None;
            for (at, raw) in part.unicode_word_indices() {
                let end = at + raw.len();
                let word = fold_text(raw);
                if word.chars().any(|c| {
                    c.is_alphabetic()
                        && (if lang == "fa" {
                            !matches!(c, '\u{0600}'..='\u{06ff}')
                        } else {
                            c > '\u{024f}'
                        })
                }) {
                    other_script = true;
                    last = None;
                    continue;
                }
                if exceptions.contains(&word) || !raw.chars().any(char::is_alphabetic) {
                    last = None;
                    continue;
                }
                usable = true;
                let pair = last.take().filter(|(_, end, _): &(usize, usize, String)| {
                    part[*end..at].chars().all(char::is_whitespace)
                });
                let hint = spelling(lang, &word)
                    .map(|s| (at, "Spelling", s.to_owned()))
                    .or_else(|| {
                        let (start, stop, left) = pair?;
                        if left == word {
                            return Some((start, "Repeated word", part[start..stop].to_owned()));
                        }
                        agreement(lang, &left, &word)
                            .map(|s| (start, "Agreement", format!("{} {s}", &part[start..stop])))
                    });
                if let Some((start, kind, suggestion)) = hint {
                    hints += 1;
                    ensure!(
                        hints <= MAX_HINTS,
                        "Over 5,000 suggestions. Narrow the selection."
                    );
                    let excerpt = &part[part.ceil_char_boundary(start.saturating_sub(64))
                        ..part.floor_char_boundary((end + 64).min(part.len()))];
                    add.execute(params![
                        text(row, "url"),
                        lang,
                        kind,
                        &part[start..end],
                        suggestion,
                        excerpt
                    ])?;
                }
                last = Some((at, end, word));
            }
        }
        mixed += usize::from(other_script);
        no_words += usize::from(!usable);
        Ok(())
    })?;
    drop(add);
    Ok(Insights {
        db,
        budget: source.budget(),
        columns: &[
            "URL",
            "Language",
            "Review",
            "Original",
            "Possible correction",
            "Excerpt",
        ],
        sql: "SELECT json_array(url,lang,kind,original,suggestion,excerpt) FROM review ORDER BY url,rowid",
        coverage: json!({
            "population":population, "members":members, "measured":members-missing-unsupported-no_words,
            "noWords":no_words, "earlierCapture":earlier, "missing":missing, "unsupported":unsupported,
            "limited":limited, "mixedScript":mixed
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visible_samples_respect_hidden_subtrees_and_canonical_equivalence() -> Result<()> {
        let page = crate::context::Context::from_html(
            "https://example.test/",
            "<html lang=pt><body><section hidden><h2>excessão</h2></section><h2 aria-hidden=TRUE>teh</h2><h2>No\u{301}s e\u{301}<script>excessão</script><i aria-hidden=true>excessão</i> uma excessão</h2></body></html>",
        );
        let sample = crate::explorer::analysis_text(&page);
        assert_eq!(
            sample["headings"],
            json!(["No\u{301}s e\u{301} uma excessão"])
        );
        assert_eq!(sample["body"], sample["headings"][0]);
        let data = json!({"rows":[{"url":"a","analysisText":sample},
            {"url":"b","analysisText":{"lang":"en","headings":["متن فارسی"]}}]});
        let filters = Filters::parse("editorial", |k| match k {
            "terms" => Some("excessa\u{303}o"),
            "textSource" => Some("headings"),
            _ => None,
        })?;
        let results = analyze(
            &Source::borrowed(&data).unwrap(),
            &InventoryQuery::parse(|_| None)?,
            &filters,
        )?
        .page(0, 20)?;
        assert_eq!(results["total"], 1);
        assert_eq!(results["rows"][0][4], "No\u{301}s somos");
        assert_eq!(results["coverage"]["noWords"], 1);
        assert_eq!(results["coverage"]["measured"], 1);
        Ok(())
    }

    #[test]
    fn editorial_review_respects_languages_boundaries_and_exceptions() -> Result<()> {
        let data = json!({"rows":[
            {"url":"a","analysisText":{"lang":"en-GB","body":"Teh product. They is happy. Happy. Teh","bodyLimited":true}},
            {"url":"b","analysisText":{"lang":"pt-BR","body":"Nós é uma excessão"}},
            {"url":"c","analysisText":{"lang":"fa","body":"ما هستم و و میشود Sonjoo"}},
            {"url":"d","analysisText":{"lang":"de","body":"they is"}},
            {"url":"e"}]});
        let source = Source::borrowed(&data).unwrap();
        let filters = Filters::parse("editorial", |k| (k == "terms").then_some("TEH"))?;
        let results = analyze(&source, &InventoryQuery::parse(|_| None)?, &filters)?.page(0, 20)?;
        assert_eq!(results["total"], 6);
        for key in ["missing", "unsupported", "mixedScript", "limited"] {
            assert_eq!(results["coverage"][key], 1);
        }
        assert_eq!(results["rows"][0][4], "They are");
        assert_eq!(results["rows"][1][4], "Nós somos");
        assert_eq!(results["rows"][5][4], "می‌شود");
        Ok(())
    }
}
