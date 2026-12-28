//! Local proofreading hints on explicitly retained text. Never emit audit findings.
use super::*;
use crate::context::fold_text;
use std::collections::HashSet;
use unicode_segmentation::UnicodeSegmentation;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_HINTS: usize = 5000;

const LANGUAGES: [&str; 7] = ["en", "pt", "fa", "ar", "es", "tr", "ru"];
const RULES: [&str; 3] = ["Spelling", "Agreement", "Repeated word"];

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Preferences {
    host: String,
    words: std::collections::BTreeMap<String, Vec<String>>,
    rules: HashSet<String>,
    ignored: HashSet<String>,
    terms: String,
}

fn normalize(lang: &str, word: &str) -> String {
    match lang {
        "fa" => fold_text(word).replace(['ي', 'ى'], "ی").replace('ك', "ک"),
        "ar" => fold_text(word).replace('ی', "ي").replace('ک', "ك"),
        "tr" => fold_text(&word.replace('İ', "i").replace('I', "ı")),
        _ => fold_text(word),
    }
}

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
        ("en", "enviroment") => "environment",
        ("en", "neccessary") => "necessary",
        ("pt", "imprecionante") => "impressionante",
        ("pt", "beneficiente") => "beneficente",
        ("fa", "میتواند") => "می‌تواند",
        ("fa", "نمیشود") => "نمی‌شود",
        ("ar", "هاذا") => "هذا",
        ("ar", "لاكن") => "لكن",
        ("ar", "هاذه") => "هذه",
        ("es", "tambien") => "también",
        ("es", "exelente") => "excelente",
        ("es", "nesesario") => "necesario",
        ("tr", "yanlız") => "yalnız",
        ("tr", "herkez") => "herkes",
        ("tr", "yalnış") => "yanlış",
        ("ru", "пожалуста") => "пожалуйста",
        ("ru", "вообщем") => "в общем",
        ("ru", "превет") => "привет",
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
        ("en", "they" | "we" | "you", "does") => "do",
        ("pt", "eles" | "elas" | "vocês", "tem") => "têm",
        ("fa", "شما", "دارم" | "داریم") => "دارید",
        ("ar", "نحن", "يعملون") => "نعمل",
        ("es", "nosotros" | "nosotras", "es" | "son") => "somos",
        ("tr", "biz", "gidiyorum") => "gidiyoruz",
        ("ru", "мы", "идёт" | "идет") => "идём",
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
    let prefs: Preferences = filters
        .review
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default();
    ensure!(
        prefs.rules.len() < RULES.len(),
        "Keep at least one check active."
    );
    ensure!(
        prefs.terms.chars().count() <= 512
            && prefs.ignored.len() <= 100
            && prefs.rules.iter().all(|s| RULES.contains(&s.as_str())),
        "Invalid editorial exclusions."
    );
    let mut dictionary = std::collections::HashMap::new();
    for (lang, words) in &prefs.words {
        ensure!(
            !prefs.host.is_empty() && LANGUAGES.contains(&lang.as_str()) && words.len() <= 200,
            "Choose a site and up to 200 words per language."
        );
        let mut normalized = HashSet::new();
        for word in words {
            ensure!(
                word.chars().count() <= 64 && word.unicode_words().eq([word.as_str()]),
                "Use individual dictionary words of up to 64 characters."
            );
            normalized.insert(normalize(lang, word));
        }
        dictionary.insert(lang.as_str(), normalized);
    }
    let exceptions: HashSet<_> = filters
        .terms
        .split(',')
        .chain(prefs.terms.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    ensure!(
        exceptions.len() <= 50 && exceptions.iter().all(|s| s.unicode_words().eq([*s])),
        "Enter up to 50 individual words separated by commas."
    );
    let exceptions: std::collections::HashMap<_, HashSet<_>> = LANGUAGES
        .into_iter()
        .map(|language| {
            (
                language,
                exceptions
                    .iter()
                    .map(|term| normalize(language, term))
                    .collect(),
            )
        })
        .collect();
    let db = crate::resource::scratch()?;
    db.execute_batch("CREATE TABLE review(url TEXT, lang TEXT, kind TEXT, original TEXT, suggestion TEXT, excerpt TEXT, part INTEGER, start INTEGER, end INTEGER)")?;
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
    let mut add = db.prepare("INSERT INTO review VALUES(?,?,?,?,?,?,?,?,?)")?;
    let mut applied = std::collections::BTreeSet::new();
    let code = crate::rules::compiled_regex(
        r"\x60[^\x60]*\x60|https?://\S+|\S+@\S+|\b(?:const|let|var|fn|def)\s+[\w$]+\s*[=(][^;\n]*|[\w.]+\([^()]*\)",
    );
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
        if !LANGUAGES.contains(&lang) {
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
        let url = text(row, "url");
        let accepted = dictionary.get(lang).filter(|_| {
            url::Url::parse(url).is_ok_and(|u| u.host_str() == Some(prefs.host.as_str()))
        });
        for (index, part) in parts.iter().enumerate() {
            bytes += part.len();
            ensure!(
                bytes <= MAX_BYTES,
                "Text exceeds 2 MiB. Narrow the selection."
            );
            let mut last = None;
            let mut snippets = code.find_iter(part).peekable();
            for (at, raw) in part.unicode_word_indices() {
                let end = at + raw.len();
                while snippets.peek().is_some_and(|s| s.end() <= at) {
                    snippets.next();
                }
                if snippets.peek().is_some_and(|s| s.start() < end) {
                    last = None;
                    continue;
                }
                let word = normalize(lang, raw);
                if word.chars().any(|c| {
                    c.is_alphabetic()
                        && match lang {
                            "ar" | "fa" => !matches!(c, '\u{0600}'..='\u{06ff}'),
                            "ru" => !matches!(c, '\u{0400}'..='\u{052f}'),
                            _ => c > '\u{024f}',
                        }
                }) {
                    other_script = true;
                    last = None;
                    continue;
                }
                if exceptions[lang].contains(&word)
                    || accepted.is_some_and(|words| words.contains(&word))
                    || !raw.chars().any(char::is_alphabetic)
                    || raw.chars().skip(1).any(char::is_uppercase)
                {
                    last = None;
                    continue;
                }
                usable = true;
                let pair = last.take().filter(|(_, end, _): &(usize, usize, String)| {
                    part[*end..at].chars().all(char::is_whitespace)
                });
                let hint = spelling(lang, &word)
                    .filter(|_| !prefs.rules.contains("Spelling"))
                    .map(|s| (at, "Spelling", s.to_owned()))
                    .or_else(|| {
                        let (start, stop, left) = pair?;
                        if left == word
                            && !prefs.rules.contains("Repeated word")
                            && !(lang == "en" && matches!(word.as_str(), "had" | "that"))
                        {
                            return Some((start, "Repeated word", part[start..stop].to_owned()));
                        }
                        agreement(lang, &left, &word)
                            .filter(|_| !prefs.rules.contains("Agreement"))
                            .map(|s| (start, "Agreement", format!("{} {s}", &part[start..stop])))
                    });
                if let Some((start, kind, suggestion)) = hint
                    && !prefs
                        .ignored
                        .contains(&format!("{url}|{}|{start}|{kind}", index + 1))
                {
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
                        excerpt,
                        index + 1,
                        start,
                        end
                    ])?;
                }
                last = Some((at, end, word));
            }
        }
        if usable {
            applied.insert(language);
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
            "Part",
            "Start byte",
            "End byte",
        ],
        sql: "SELECT json_array(url,lang,kind,original,suggestion,excerpt,part,start,end) FROM review ORDER BY url,rowid",
        coverage: json!({
            "languages":applied,"rules":RULES.into_iter().filter(|r|!prefs.rules.contains(*r)).collect::<Vec<_>>(), "ignored":prefs.ignored.len(),
            "population":population, "members":members, "measured":members-missing-unsupported-no_words,
            "noWords":no_words, "earlierCapture":earlier, "missing":missing, "unsupported":unsupported,
            "limited":limited, "mixedScript":mixed
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check(rows: Value, settings: Value) -> Result<Value> {
        let options = settings.to_string();
        let data = json!({"rows":rows});
        let filters = Filters::parse("editorial", |k| {
            (k == "reviewOptions").then_some(options.as_str())
        })?;
        analyze(
            &Source::borrowed(&data).unwrap(),
            &InventoryQuery::parse(|_| None)?,
            &filters,
        )?
        .page(0, 100)
    }

    #[test]
    fn prose_is_not_code_and_ignore_terms_use_the_sample_language() -> Result<()> {
        let data = check(
            json!([
                {"url":"a","analysisText":{"lang":"en","body":"Please let us check teh outlet to see teh offer."}},
                {"url":"b","analysisText":{"lang":"fa","body":"این کار نميشود."}}
            ]),
            json!({"terms":"نميشود"}),
        )?;
        assert_eq!(data["total"], 2);
        assert!(
            data["rows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row[3] == "teh")
        );
        Ok(())
    }

    #[test]
    fn seven_languages_preserve_original_positions_and_skip_code() -> Result<()> {
        for (lang, errors, clean) in [
            (
                "en",
                "They does work in an enviroment.",
                "They do work. I had had tea. TeH. const teh = 1;",
            ),
            (
                "pt",
                "Eles tem um livro imprecionante.",
                "Eles têm um livro impressionante.",
            ),
            ("fa", "شما دارم و نميشود", "شما دارید و نمی‌شود"),
            ("ar", "نحن يعملون هاذا", "نحن نعمل هنا"),
            ("es", "Nosotros es exelente.", "Nosotros somos excelentes."),
            ("tr", "Biz gidiyorum yanlız.", "Biz yalnız gidiyoruz."),
            ("ru", "Мы идет пожалуста.", "Мы идём, пожалуйста."),
        ] {
            let body = format!("🌱 {errors}");
            let data = check(
                json!([
                    {"url":"a","analysisText":{"lang":lang,"body":body}},
                    {"url":"b","analysisText":{"lang":lang,"body":clean}}
                ]),
                json!({}),
            )?;
            assert_eq!(data["total"], 2, "{lang}: {data}");
            for hint in data["rows"].as_array().unwrap() {
                assert_eq!(hint[0], "a");
                assert_eq!(
                    &body[hint[7].as_u64().unwrap() as usize..hint[8].as_u64().unwrap() as usize],
                    hint[3]
                );
            }
        }
        Ok(())
    }

    #[test]
    fn dictionary_is_scoped_and_exclusions_are_per_rule_or_occurrence() -> Result<()> {
        let pages = json!([
            {"url":"https://a.test/","analysisText":{"lang":"en","body":"teh. They is."}},
            {"url":"https://b.test/","analysisText":{"lang":"en","body":"teh. They is."}},
            {"url":"https://a.test/es","analysisText":{"lang":"es","body":"tambien"}},
            {"url":"https://a.test/code","analysisText":{"lang":"en","body":"call(teh)"}}
        ]);
        let data = check(
            pages,
            json!({"host":"a.test","words":{"en":["Teh","tambien"]},"rules":["Agreement"],"ignored":["https://b.test/|1|0|Spelling"]}),
        )?;
        assert_eq!(data["total"], 1);
        assert_eq!(data["rows"][0][3], "tambien");
        assert_eq!(data["coverage"]["noWords"], 1);
        assert_eq!(data["coverage"]["languages"], json!(["en", "es"]));
        Ok(())
    }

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
