use super::*;
use crate::rules::language;
use icu_normalizer::ComposingNormalizerBorrowed;
use std::{borrow::Cow, collections::HashMap, sync::LazyLock};
use unicode_segmentation::UnicodeSegmentation;
fn pixel_width(s: &str) -> u64 {
    s.chars()
        .map(|c| {
            if c == ' ' {
                4.
            } else if c.is_ascii_uppercase() {
                9.5
            } else if c.is_ascii_lowercase() || c.is_ascii_digit() {
                7.5
            } else if ".,:;!|il1".contains(c) {
                4.
            } else if "mwMW".contains(c) {
                11.
            } else {
                7.5
            }
        })
        .sum::<f64>()
        .round() as u64
}
pub(super) fn run(ctx: &Context) -> Vec<Value> {
    let main = ctx.main_text_with_block_boundaries();
    let n = main.unicode_words().count();
    let english = english_sample(ctx, &main);
    let persian = language::persian_page(ctx) && language::persian_text(&main);
    let dictionary = crate::context::needs_word_dictionary(&main);
    let words = (!dictionary).then_some(n);
    let comparison = ctx
        .rule_enabled("content-thin-vs-site")
        .then(|| thin_site(ctx, words));
    let mut d = json!({"wordCount":n,"thresholds":{"fail":100,"warn":300,"optimal":{"min":500,"max":2500}}});
    let count = if !english {
        article_length(
            ctx,
            &main,
            words,
            comparison
                .as_ref()
                .is_some_and(|row| row["status"] != "not-measured"),
        )
    } else if dictionary {
        word_segmentation_unavailable("content-word-count")
    } else if n < 100 {
        d["impact"] =
            json!("Pages with very little content rarely rank well and may be seen as low quality");
        d["recommendation"] = json!(
            "Expand content to at least 300 words, or consider consolidating with other pages"
        );
        fail(
            "content-word-count",
            format!("Extremely thin content: {n} words (minimum 100 recommended)"),
            d,
        )
    } else if n < 300 {
        d["impact"] = json!("Thin content may struggle to rank for competitive queries");
        d["recommendation"] = json!(
            "Add more comprehensive content covering the topic thoroughly. Aim for 500+ words for standard pages, 1000+ for in-depth articles."
        );
        warn(
            "content-word-count",
            format!("Thin content detected: {n} words (300+ recommended)"),
            d,
        )
    } else {
        d["isOptimal"] = json!((500..=2500).contains(&n));
        d["isVeryLong"] = json!(n > 2500);
        pass(
            "content-word-count",
            format!(
                "Adequate content length: {n} words{}",
                if n > 2500 {
                    " (consider breaking into multiple focused articles for very long content)"
                } else if n >= 500 {
                    " (optimal range)"
                } else {
                    ""
                }
            ),
            d,
        )
    };
    let mut out = vec![
        count,
        if persian {
            persian_reading(ctx, &main)
        } else {
            reading(ctx, &main, english)
        },
        keywords(&main, english, persian),
        if dictionary {
            word_segmentation_unavailable("content-article-links")
        } else {
            article_links(ctx, n)
        },
        broken_html(ctx),
        meta_body(ctx),
        mime(ctx),
    ];
    drop(main);
    let headings: Vec<_> = ctx
        .select("h1,h2,h3,h4,h5,h6")
        .iter()
        .map(|e| (e.value().name()[1..].parse::<u64>().unwrap_or(1), text(*e)))
        .collect();
    let structure: Vec<_> = headings
        .iter()
        .map(|(level, s)| json!({"level":level,"text":short(s,50)}))
        .collect();
    let mut issues = vec![];
    if let Some((level, _)) = headings.first()
        && *level != 1
    {
        issues.push(format!(
            "Document should start with an <h1>, but starts with <h{level}>"
        ))
    }
    for pair in headings.windows(2) {
        let (a, b) = (pair[0].0, pair[1].0);
        if b > a + 1 {
            issues.push(format!(
                "Skipped heading level: <h{a}> followed by <h{b}> (missing h{})",
                a + 1
            ))
        }
    }
    out.push(if headings.is_empty() {
        fail(
            "content-heading-hierarchy",
            "No headings found in the document",
            json!({"headingCount":0}),
        )
    } else if !issues.is_empty() {
        warn(
            "content-heading-hierarchy",
            format!(
                "Heading hierarchy issues found: {} problem(s)",
                issues.len()
            ),
            json!({"issues":issues,"headingCount":headings.len(),"structure":structure}),
        )
    } else {
        pass(
            "content-heading-hierarchy",
            "Heading hierarchy is correct",
            json!({"headingCount":headings.len(),"structure":structure}),
        )
    });
    out.push(heading_length(&headings));
    let mut unique: Vec<(String, &str, Vec<u64>)> = vec![];
    for (l, s) in &headings {
        let key = normalize(s);
        if key.is_empty() {
            continue;
        }
        if let Some((_, _, levels)) = unique.iter_mut().find(|(k, _, _)| k == &key) {
            levels.push(*l)
        } else {
            unique.push((key, s, vec![*l]))
        }
    }
    let duplicates: Vec<_> = unique
        .iter()
        .filter(|(_, _, v)| v.len() > 1)
        .map(|(key, original, v)| json!({"text":short(key,50),"originalText":short(original,50),"count":v.len(),"levels":v}))
        .collect();
    out.push(if unique.is_empty(){pass("content-heading-unique","No headings found to check",json!({"headingCount":0}))}else if !duplicates.is_empty(){let total:usize=unique.iter().filter(|(_,_,v)|v.len()>1).map(|(_,_,v)|v.len()).sum();warn("content-heading-unique",format!("Found {} duplicate heading text(s) ({total} total occurrences)",duplicates.len()),json!({"uniqueHeadings":unique.len(),"duplicateCount":duplicates.len(),"duplicates":duplicates}))}else{pass("content-heading-unique",format!("All {} headings have unique content",unique.len()),json!({"uniqueHeadings":unique.len(),"duplicateCount":0}))});
    let body = ctx.body_text();
    out.push(ratio(ctx, &body));
    let title = ctx.text("title:not(svg title)");
    let h1 = ctx.text("h1");
    let desc = ctx
        .first("meta[name=description]")
        .and_then(|e| e.attr("content"))
        .unwrap_or_default()
        .trim();
    let normalized_title = normalize(&title);
    let normalized_h1 = normalize(&h1);
    out.push(if title.is_empty()||h1.is_empty(){pass("content-title-same-as-h1","Title or H1 is missing (handled by other rules)",json!({"title":if title.is_empty(){Value::Null}else{json!(title)},"h1":if h1.is_empty(){Value::Null}else{json!(h1)},"reason":"skipped"}))}else{let mut d=json!({"title":title,"h1":h1,"normalizedTitle":normalized_title,"normalizedH1":normalized_h1});if normalized_title==normalized_h1{d["impact"]=json!("Identical title and H1 miss an opportunity for keyword variety in SERPs");d["recommendation"]=json!("Differentiate the title from the H1. For example, add your brand name to the title or use a slightly different phrasing to target additional keywords.");warn("content-title-same-as-h1","Title tag and H1 heading are identical",d)}else{pass("content-title-same-as-h1","Title tag and H1 heading are different",d)}});
    out.push(if title.is_empty()||desc.is_empty(){pass("content-title-same-as-description","Title or meta description is missing (handled by other rules)",json!({"title":if title.is_empty(){Value::Null}else{json!(title)},"description":if desc.is_empty(){Value::Null}else{json!(desc)},"reason":"skipped"}))}else if normalized_title==normalize(desc){warn("content-title-same-as-description","Title tag and meta description are identical",json!({"title":title,"description":desc,"impact":"Identical title and description waste the SERP snippet and give searchers no additional context","recommendation":"Write a distinct meta description that expands on the title and encourages clicks from search results"}))}else{pass("content-title-same-as-description","Title tag and meta description are different",json!({"title":title,"description":desc}))});
    out.extend(widths(&title, desc));
    out.extend(shipped_text(ctx));
    out.extend(cross_page(ctx, desc, &h1, &body));
    out.extend(comparison);
    out.push(title_pattern(ctx));
    out
}
fn heading_length(headings: &[(u64, String)]) -> Value {
    const ID: &str = "content-heading-length";
    if headings.is_empty() {
        return pass(ID, "No headings found to check", json!({"headingCount":0}));
    }
    let mut issues = Vec::new();
    let mut short_count = 0usize;
    for (level, heading) in headings {
        if crate::context::needs_word_dictionary(heading) {
            return not_measured(
                ID,
                "The built-in heading length range is not calibrated for this text",
                json!({"headingCount":headings.len()}),
                "could-not-verify",
            );
        }
        let length = heading.graphemes(true).count();
        if length == 0 || (10..=70).contains(&length) {
            continue;
        }
        short_count += usize::from(length < 10);
        issues.push(
            json!({"level":level, "text":short(heading,80), "length":length,
            "issue":if length < 10 {"too-short"} else {"too-long"}}),
        );
    }
    if issues.is_empty() {
        return pass(
            ID,
            format!("All {} headings have appropriate length", headings.len()),
            json!({"headingCount":headings.len(),"minLength":10,"maxLength":70}),
        );
    }
    let long_count = issues.len() - short_count;
    let mut parts = Vec::new();
    if short_count > 0 {
        parts.push(format!("{short_count} too short (<10 chars)"));
    }
    if long_count > 0 {
        parts.push(format!("{long_count} too long (>70 chars)"));
    }
    warn(
        ID,
        format!("Heading length issues: {}", parts.join(", ")),
        json!({"headingCount":headings.len(),"issueCount":issues.len(),"tooShort":short_count,
            "tooLong":long_count,"issues":issues,"minLength":10,"maxLength":70}),
    )
}

fn widths(title: &str, desc: &str) -> Vec<Value> {
    let mut out = vec![];
    for (id, text, field, label, good, warn_width) in [
        (
            "content-title-pixel-width",
            title,
            "title",
            "Title",
            580,
            620,
        ),
        (
            "content-description-pixel-width",
            desc,
            "description",
            "Meta description",
            920,
            990,
        ),
    ] {
        if text.is_empty() {
            out.push(pass(
                id,
                if field == "title" {
                    "No title tag found (handled by core rules)"
                } else {
                    "No meta description found (handled by other rules)"
                },
                json!({field:Value::Null,"reason":"skipped"}),
            ));
            continue;
        }
        if !text.is_ascii() {
            out.push(not_measured(
                id,
                "The character-width estimate is limited to ASCII text",
                json!({field:text,"characterCount":text.graphemes(true).count()}),
                "could-not-verify",
            ));
            continue;
        }
        let width = pixel_width(text);
        let mut d = json!({field:text,"estimatedWidth":width,"characterCount":text.graphemes(true).count(),"thresholds":{"good":good,"warn":warn_width}});
        out.push(if width>warn_width{d["impact"]=json!(if field=="title"{"Long titles may display partially depending on the search query and device"}else{"Long descriptions may display partially depending on the search query and device"});d["recommendation"]=json!(if field=="title"{"Shorten the title to fit within 580px. Move the most important keywords to the beginning."}else{"Shorten the description to fit within 920px (~155 characters). Place the most compelling information first."});fail(id,format!("{label} exceeds Sonjoo’s estimated width budget: {width}px (target {good}px)"),d)}else if width>good{d["impact"]=json!(if field=="title"{"Title is borderline and may be truncated depending on the exact font rendering"}else{"Description is borderline and may be truncated depending on exact font rendering"});d["recommendation"]=json!(if field=="title"{"Consider trimming a few characters to ensure the title displays fully in search results"}else{"Consider trimming a few characters to ensure the description displays fully in search results"});warn(id,format!("{label} may be truncated in SERP: estimated {width}px (max ~{good}px)"),d)}else{pass(id,format!("{label} meets Sonjoo’s estimated width budget: {width}px"),d)});
    }
    out
}
fn syllables(w: &str) -> usize {
    let w = w.to_lowercase();
    if w.is_empty() {
        return 0;
    }
    if w.len() <= 3 {
        return 1;
    }
    let mut p = w.as_str();
    if w.ends_with('e') && !w.ends_with("le") {
        p = &w[..w.len() - 1]
    }
    let consonant_le = w.ends_with("le") && !"aeiouy".contains(w.as_bytes()[w.len() - 3] as char);
    if consonant_le {
        p = &w[..w.len() - 2]
    }
    if w.ends_with("ed") && !"td".contains(w.as_bytes()[w.len() - 3] as char) {
        p = &w[..w.len() - 2]
    }
    static VOWELS: LazyLock<Regex> = LazyLock::new(|| Regex::new("[aeiouy]+").unwrap());
    (VOWELS.find_iter(p).count() + usize::from(consonant_le)).max(1)
}
fn word_segmentation_unavailable(id: &str) -> Value {
    not_measured(
        id,
        "Reliable word counts require language-specific segmentation for this text",
        Value::Null,
        "could-not-verify",
    )
}

pub(crate) fn reading_ease(ctx: &Context) -> Option<f64> {
    let text = ctx.main_text_with_block_boundaries();
    if !english_sample(ctx, &text) {
        return None;
    }
    reading(ctx, &text, true)["details"]["score"].as_f64()
}

fn english_sample(ctx: &Context, text: &str) -> bool {
    crate::context::english_document(&ctx.document) && !re(r"[\p{L}&&\P{Latin}]").is_match(text)
}

fn persian_reading(ctx: &Context, text: &str) -> Value {
    let words = text
        .unicode_words()
        .filter(|w| w.chars().any(char::is_alphabetic))
        .count();
    let sentences = text
        .split_sentence_bounds()
        .filter(|s| s.chars().any(char::is_alphabetic))
        .count();
    let mut details = json!({"language":ctx.attr("html","lang").or_else(||ctx.attr("html","xml:lang")),
        "method":"Persian sentence length","wordCount":words,"sentenceCount":sentences});
    let message = if words >= 50 && sentences > 0 {
        let mean = (words as f64 * 10. / sentences as f64).round() / 10.;
        details["avgWordsPerSentence"] = if mean.fract() == 0. {
            json!(mean as usize)
        } else {
            json!(mean)
        };
        format!(
            "Persian text averages {mean} words per sentence ({words} words in {sentences} sentences). No Persian reading grade is available."
        )
    } else {
        format!(
            "Persian sentence length requires 50 words ({words} observed). No Persian reading grade is available."
        )
    };
    not_measured("content-reading-level", message, details, "not-applicable")
}

fn reading(ctx: &Context, main: &str, english: bool) -> Value {
    let language = ctx
        .attr("html", "lang")
        .or_else(|| ctx.attr("html", "xml:lang"));
    let parsed_language = crate::context::document_language(&ctx.document);
    if !english {
        return not_measured(
            "content-reading-level",
            "Flesch Reading Ease requires an English text sample with a matching language declaration",
            json!({"language":language,"method":"Flesch Reading Ease"}),
            if parsed_language.is_some_and(|id| id.language.as_str() != "en") {
                "not-applicable"
            } else {
                "could-not-verify"
            },
        );
    }
    let (n, syllable_count) = main
        .unicode_words()
        .filter(|word| word.chars().any(char::is_alphabetic))
        .fold((0usize, 0usize), |(n, sum), word| {
            (n + 1, sum + syllables(word))
        });
    // A fold avoids the sentence iterator's size_hint underflow on empty input.
    let sentences = main
        .split_sentence_bounds()
        .fold(0, |count, sentence| {
            count + usize::from(sentence.chars().any(char::is_alphabetic))
        })
        .max(1);
    if n < 50 {
        return not_measured(
            "content-reading-level",
            format!("Content too short for readability analysis ({n} words)"),
            json!({"wordCount":n,"sentenceCount":sentences,"skipped":true,"reason":"Minimum 50 words required for meaningful readability analysis"}),
            "not-applicable",
        );
    }
    // Keep the decimal coefficients exact until division so an exact score on
    // a policy boundary cannot cross that boundary due to floating rounding.
    let word_count = n as i128;
    let sentence_count = sentences as i128;
    let syllable_count = syllable_count as i128;
    let numerator = 206_835 * word_count * sentence_count
        - 1_015 * word_count * word_count
        - 84_600 * syllable_count * sentence_count;
    let score = (numerator as f64 / (1_000 * word_count * sentence_count) as f64).clamp(0., 100.);
    let rounded = (score * 10.).round() / 10.;
    let label = if score >= 90. {
        "Very Easy (5th grade)"
    } else if score >= 80. {
        "Easy (6th grade)"
    } else if score >= 70. {
        "Fairly Easy (7th grade)"
    } else if score >= 60. {
        "Standard (8th-9th grade)"
    } else if score >= 50. {
        "Fairly Difficult (10th-12th grade)"
    } else if score >= 30. {
        "Difficult (college level)"
    } else {
        "Very Difficult (college graduate)"
    };
    let mut d = json!({"score":rounded,"levelDescription":label,"wordCount":n,"sentenceCount":sentences,"avgWordsPerSentence":(n as f64/sentences as f64*10.).round()/10.,"thresholds":{"optimal":{"min":60,"max":70},"acceptable":{"min":50,"max":80}}});
    if (60. ..=70.).contains(&score) {
        d["note"] =
            json!("Content is accessible to a general audience while maintaining substance");
        pass(
            "content-reading-level",
            format!("Optimal readability: {rounded} ({label})"),
            d,
        )
    } else if (50. ..=80.).contains(&score) {
        d["recommendation"] = json!(if score > 70. {
            "Content may be too simple for some topics. Consider adding more technical depth if appropriate."
        } else {
            "Content could be simplified for broader accessibility. Use shorter sentences and simpler vocabulary."
        });
        pass(
            "content-reading-level",
            format!("Acceptable readability: {rounded} ({label})"),
            d,
        )
    } else if score < 50. {
        d["impact"] = json!("Complex content may alienate general audiences and reduce engagement");
        d["recommendation"] = json!(
            "Simplify language by: using shorter sentences, replacing jargon with common words, breaking long paragraphs into smaller chunks, and using bullet points for lists."
        );
        d["note"] = json!("Technical content for expert audiences may legitimately score lower.");
        warn(
            "content-reading-level",
            format!("Content may be too complex: {rounded} ({label})"),
            d,
        )
    } else {
        d["impact"] =
            json!("Overly simple content may appear thin or lack substance for competitive topics");
        d["recommendation"] = json!(
            "Consider adding more depth and detail. Use varied sentence structures and include relevant technical terms where appropriate."
        );
        warn(
            "content-reading-level",
            format!("Content may be too simplistic: {rounded} ({label})"),
            d,
        )
    }
}
fn keywords(main: &str, english: bool, persian: bool) -> Value {
    if !english && !persian {
        return not_measured(
            "content-keyword-stuffing",
            "Keyword analysis requires a single English or Persian sample matching the page language (Persian limit 128 KiB)",
            Value::Null,
            "could-not-verify",
        );
    }
    let stripped = re(r"(?i)\b[^\s@]+@[^\s@]+\.\p{L}{2,}\b").replace_all(main, " ");
    let stripped=re(r"(?i)\bhttps?://\S+|\bwww\.\S+|\b[\p{L}\p{N}][\p{L}\p{N}-]*(?:\.[\p{L}\p{N}-]+)*\.(?:com|org|net|io|co|ai|app|dev|tv|me|info|biz|edu|gov|mil|int|eu|uk|de|fr|es|it|nl|ru|jp|cn|br|in|au|ca|ch|se|no|fi|dk|pl|tr|ir|рф|ایران)\b(?:/\S*)?").replace_all(&stripped," ");
    static STOP: LazyLock<HashSet<String>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("stopwords.json")).expect("stopword table")
    });
    let mut total = 0;
    let mut n = 0;
    let mut counts = HashMap::new();
    for word in stripped.unicode_words() {
        total += 1;
        if !word.chars().any(char::is_alphabetic) || word.graphemes(true).take(3).count() < 3 {
            continue;
        }
        let key = if persian {
            language::fold_arabic(word)
        } else if word.is_ascii() && !word.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Borrowed(word)
        } else {
            Cow::Owned(crate::context::fold_text(word))
        };
        let stop = if persian {
            language::persian_stop_word(&key)
        } else {
            STOP.contains(key.as_ref())
        };
        if !stop {
            counts.entry(key).or_insert((0, n, word)).0 += 1;
            n += 1;
        }
    }
    if n < 200 {
        return not_measured(
            "content-keyword-stuffing",
            format!("Content too short for keyword analysis ({n} content words)"),
            json!({"totalWords":total,"contentWords":n,"skipped":true,"reason":"Minimum 200 content words required. Below this, keyword density is dominated by sample size rather than by word choice."}),
            "not-applicable",
        );
    }
    let mut freq: Vec<_> = counts.into_iter().collect();
    freq.sort_unstable_by_key(|(_, (_, order, _))| *order);
    let (topic, topic_count) = freq
        .iter()
        .max_by_key(|(_, (count, order, _))| (*count, std::cmp::Reverse(*order)))
        .map(|(word, (count, _, _))| (word.clone(), *count))
        .unwrap_or_default();
    let mut over = vec![];
    let mut severe = vec![];
    for (w, (c, _, original)) in freq {
        if c < 5 {
            continue;
        }
        let density = (c as f64 / n as f64 * 10000.).round() / 100.;
        let mut value = json!({"word":w,"count":c,"density":density});
        if persian {
            value["original"] = json!(original);
        }
        if density >= 10. {
            severe.push(value)
        } else if density >= if w == topic { 8. } else { 4. } {
            over.push(value)
        }
    }
    let sort = |a: &Value, b: &Value| {
        b["density"]
            .as_f64()
            .unwrap()
            .total_cmp(&a["density"].as_f64().unwrap())
    };
    over.sort_by(sort);
    severe.sort_by(sort);
    let note = format!(
        "\"{topic}\" is treated as this page's primary topic and allowed up to 8% density before being flagged."
    );
    let mut d = json!({"totalWords":total,"contentWords":n,"topicTerm":topic,"topicTermCount":topic_count,"thresholds":{"warnDensity":4,"severeDensity":10,"topicTermAllowance":8,"minOccurrences":5},"overusedWords":over.iter().take(10).collect::<Vec<_>>(),"severelyOverusedWords":severe,"note":note});
    if let Some(worst) = severe.first() {
        d["topOffenders"] = json!(severe.iter().take(3).collect::<Vec<_>>());
        d["impact"] = json!(
            "Density above 10% is high enough that the repetition is likely noticeable to readers. Verify it reads naturally before acting."
        );
        d["recommendation"] = json!(
            "Read the affected passages aloud. If the repetition sounds forced, vary the wording with synonyms and related terms. If it reads naturally, no change is needed."
        );
        warn(
            "content-keyword-stuffing",
            format!(
                "Very high keyword density: \"{}\" appears {} times ({}%)",
                worst["word"].as_str().unwrap(),
                worst["count"],
                worst["density"].as_f64().unwrap_or(0.0)
            ),
            d,
        )
    } else if over.len() >= 3 {
        d["topOffenders"] = json!(over.iter().take(3).collect::<Vec<_>>());
        d["impact"] = json!(
            "Several terms repeat more than usual. This is often legitimate for a focused page, so treat it as a prompt to review rather than a defect."
        );
        d["recommendation"] = json!(
            "Check whether the flagged terms read naturally in context. Vary the wording only where the repetition feels mechanical."
        );
        warn(
            "content-keyword-stuffing",
            format!("{} terms exceed 4% density", over.len()),
            d,
        )
    } else {
        d["note"] = json!(format!(
            "Keyword density is within acceptable limits. {note}"
        ));
        pass(
            "content-keyword-stuffing",
            "No keyword stuffing detected",
            d,
        )
    }
}
fn article_links(ctx: &Context, words: usize) -> Value {
    static CHROME: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse("script,style,noscript,nav,footer,header,aside,[role=navigation],[role=banner],[role=contentinfo],[aria-hidden=true],.nav,.navigation,.footer,.header,.sidebar").unwrap()
    });
    let mut internal = 0;
    let mut external = 0;
    static LINKS: LazyLock<Selector> = LazyLock::new(|| Selector::parse("body a[href]").unwrap());
    for e in ctx.document.select(&LINKS) {
        if inside(e, &CHROME) {
            continue;
        }
        if let Some(u) = ctx.resolve(e.value().attr("href").unwrap_or("")) {
            if !["http", "https"].contains(&u.scheme()) {
                continue;
            }
            if u.host_str() == ctx.url.host_str() {
                internal += 1
            } else {
                external += 1
            }
        }
    }
    let links = internal + external;
    if words < 100 {
        return pass(
            "content-article-links",
            format!("Content too short for link density check ({words} words)"),
            json!({"wordCount":words,"linkCount":links,"skipped":true,"reason":"Minimum 100 words required for meaningful link density analysis"}),
        );
    }
    let ratio = links as f64 / words as f64 * 100.;
    let rounded = (ratio * 100.).round() / 100.;
    let mut d = json!({"wordCount":words,"totalLinks":links,"internalLinks":internal,"externalLinks":external,"linksPer100Words":rounded,"thresholds":{"min":0.5,"max":5}});
    if ratio < 0.5 {
        let suggested = (words as f64 * 0.5 / 100.).ceil() as usize;
        d["impact"] =
            json!("Sparse linking misses opportunities for internal SEO and external citations");
        d["recommendation"] = json!(format!(
            "Add more relevant links. For {words} words, aim for at least {suggested} links. Include internal links to related content and external links to authoritative sources."
        ));
        warn(
            "content-article-links",
            format!("Link density too low: {rounded} links per 100 words (minimum 0.5)"),
            d,
        )
    } else if ratio > 5. {
        d["impact"] = json!("Excessive linking can appear spammy and dilute page authority");
        d["recommendation"] = json!(
            "Remove less relevant links. Focus on quality over quantity - each link should provide clear value to users."
        );
        warn(
            "content-article-links",
            format!("Link density too high: {rounded} links per 100 words (maximum 5)"),
            d,
        )
    } else {
        d["recommendation"] = json!(if internal == 0 {
            "Consider adding internal links to related content"
        } else if external == 0 {
            "Consider adding external links to authoritative sources"
        } else {
            "Good mix of internal and external links"
        });
        pass(
            "content-article-links",
            format!("Link density is appropriate: {rounded} links per 100 words"),
            d,
        )
    }
}
fn ratio(ctx: &Context, body: &str) -> Value {
    let html = ctx.html.encode_utf16().count();
    let text = body.encode_utf16().count();
    if html == 0 {
        return fail(
            "content-text-html-ratio",
            "Page has no HTML content",
            json!({"htmlLength":0,"textLength":0,"ratio":0}),
        );
    }
    let ratio = text as f64 / html as f64 * 100.;
    let rounded = (ratio * 10.).round() / 10.;
    let mut d = json!({"textLength":text,"htmlLength":html,"ratio":rounded,"thresholds":{"good":25,"low":10}});
    let message = format!("{rounded}% ({text} text / {html} HTML UTF-16 code units)");
    if ratio < 10. {
        d["impact"] = json!(
            "Extremely low text ratio suggests too much code and too little content for search engines to index"
        );
        d["recommendation"] = json!(
            "Reduce unnecessary markup, inline styles, and scripts. Add more meaningful text content."
        );
        fail(
            "content-text-html-ratio",
            format!("Very low text-to-HTML ratio: {message}"),
            d,
        )
    } else if ratio < 25. {
        d["impact"] = json!("Low text ratio may indicate bloated code or insufficient content");
        d["recommendation"] = json!(
            "Aim for at least 25% text-to-HTML ratio by reducing code bloat or adding more content"
        );
        warn(
            "content-text-html-ratio",
            format!("Low text-to-HTML ratio: {message}"),
            d,
        )
    } else {
        pass(
            "content-text-html-ratio",
            format!("Good text-to-HTML ratio: {message}"),
            d,
        )
    }
}
fn broken_html(ctx: &Context) -> Value {
    static LABEL: LazyLock<Selector> = LazyLock::new(|| Selector::parse("label").unwrap());
    let mut issues = vec![];
    let mut ids: Vec<(&str, usize)> = vec![];
    for e in ctx.select("[id]") {
        if let Some(id) = e.value().attr("id").filter(|s| !s.is_empty()) {
            if let Some((_, n)) = ids.iter_mut().find(|(s, _)| *s == id) {
                *n += 1
            } else {
                ids.push((id, 1))
            }
        }
    }
    for (id, n) in ids {
        if n > 1 {
            issues.push(json!({"type":"duplicate-id","element":format!("#{id}"),"details":format!("ID \"{id}\" appears {n} times (IDs must be unique)")}))
        }
    }
    // HTML's transparent anchor content model can contain flow content.
    for inline in ["span", "em", "strong", "b", "i", "label"] {
        for block in [
            "div", "p", "section", "article", "ul", "ol", "table", "form",
        ] {
            let n = ctx.count(&format!("{inline} > {block}"));
            if n > 0 {
                issues.push(json!({"type":"invalid-nesting","element":format!("<{inline}> > <{block}>"),"details":format!("Block element <{block}> inside inline element <{inline}> (found {n})")}))
            }
        }
    }
    let n = ctx.count("img:not([src]),img[src='']");
    if n > 0 {
        issues.push(json!({"type":"missing-attribute","element":"<img>","details":format!("{n} image(s) without src attribute")}))
    }
    for e in ctx.select("h1,h2,h3,h4,h5,h6") {
        if text(e).is_empty() {
            issues.push(json!({"type":"empty-element","element":format!("<{}>",e.value().name()),"details":"Empty heading element"}))
        }
    }
    for e in ctx.select("button") {
        let named = !text(e).is_empty()
            || ["aria-label", "title"]
                .iter()
                .any(|a| e.value().attr(a).is_some_and(|s| !s.trim().is_empty()))
            || e.value().attr("aria-labelledby").is_some_and(|s| {
                s.split_whitespace()
                    .any(|id| !ctx.text(&format!("[id=\"{id}\"]")).is_empty())
            })
            || select_in(e, "img[alt]")
                .iter()
                .any(|e| !e.value().attr("alt").unwrap_or("").trim().is_empty());
        if !named {
            issues.push(json!({"type":"empty-element","element":"<button>","details":"Empty button without accessible label"}))
        }
    }
    for e in ctx.select("input:not([type=hidden]):not([type=submit]):not([type=button])") {
        let labelled = ["aria-label", "aria-labelledby", "title", "placeholder"]
            .iter()
            .any(|a| e.value().attr(a).is_some_and(|s| !s.is_empty()))
            || inside(e, &LABEL)
            || e.value()
                .attr("id")
                .is_some_and(|id| ctx.has(&format!("label[for=\"{id}\"]")));
        if !labelled {
            issues.push(json!({"type":"accessibility","element":"<input>","details":"Form input without label or accessible name"}))
        }
    }
    for tag in ["center", "font", "marquee", "blink", "strike", "big", "tt"] {
        let n = ctx.count(tag);
        if n > 0 {
            issues.push(json!({"type":"deprecated-element","element":format!("<{tag}>"),"details":format!("Deprecated element found ({n} instance{})",if n>1{"s"}else{""})}))
        }
    }
    let critical = issues
        .iter()
        .filter(|v| v["type"] == "duplicate-id" || v["type"] == "invalid-nesting")
        .count();
    let mut categories = json!({});
    for t in [
        "duplicate-id",
        "invalid-nesting",
        "missing-attribute",
        "empty-element",
        "accessibility",
        "deprecated-element",
    ] {
        categories[t] = json!(issues.iter().filter(|v| v["type"] == t).count())
    }
    let n = issues.len();
    let mut d = json!({"issueCount":n,"criticalCount":critical,"minorCount":n-critical,"issues":issues.iter().take(15).collect::<Vec<_>>(),"categories":categories});
    if n >= 4 {
        d["impact"] = json!(
            "Malformed HTML can cause rendering issues, accessibility problems, and may confuse search engine parsers"
        );
        d["recommendation"] = json!(
            "Use an HTML validator to identify and fix structural issues. Prioritize duplicate IDs and nesting errors."
        );
        fail(
            "content-broken-html",
            format!("Significant HTML structure issues: {n} problems found"),
            d,
        )
    } else if n > 0 {
        d["impact"] =
            json!("Minor HTML issues may affect accessibility or cause subtle rendering problems");
        d["recommendation"] = json!(
            "Fix the markup errors listed. A browser often repairs broken HTML silently; a crawler reading the raw source may not."
        );
        warn(
            "content-broken-html",
            format!(
                "HTML structure issues found: {n} problem{}",
                if n > 1 { "s" } else { "" }
            ),
            d,
        )
    } else {
        d["note"] = json!("HTML structure appears well-formed");
        pass(
            "content-broken-html",
            "No significant HTML structure issues detected",
            d,
        )
    }
}
fn meta_body(ctx: &Context) -> Value {
    static RDFA: LazyLock<Selector> =
        LazyLock::new(|| Selector::parse("[typeof],[vocab]").unwrap());
    let mut issues = vec![];
    for e in ctx.select("body meta") {
        if e.value().attr("itemprop").is_some()
            || (e.value().attr("property").is_some() && inside(e, &RDFA))
        {
            continue;
        }
        let tag = ["name", "property", "http-equiv", "charset"]
            .iter()
            .find_map(|a| e.value().attr(a).map(|v| format!("<meta {a}=\"{v}\">")))
            .unwrap_or_else(|| "<meta>".to_owned());
        let mut d = json!({"tag":tag});
        if let Some(s) = e.value().attr("content").filter(|s| !s.is_empty()) {
            d["content"] = json!(format!(
                "{}{}",
                truncate(s, 50),
                if length(s) >= 50 { "..." } else { "" }
            ))
        }
        issues.push(d)
    }
    if let Some(e) = ctx.first("body title:not(svg title)") {
        issues.push(json!({"tag":"<title>","content":truncate(&text(e),50)}))
    }
    for e in
        ctx.select("body link[rel=canonical],body link[rel=icon],body link[rel='shortcut icon']")
    {
        let mut d = json!({"tag":format!("<link rel=\"{}\">",e.value().attr("rel").unwrap_or(""))});
        if let Some(s) = e.value().attr("href") {
            d["content"] = json!(truncate(s, 50))
        }
        issues.push(d)
    }
    if issues.is_empty() {
        pass(
            "content-meta-in-body",
            "All meta elements are correctly placed in document head",
            json!({"checkedElements":["<meta>","<title>","<link rel=\"canonical\">","<link rel=\"icon\">"]}),
        )
    } else {
        fail(
            "content-meta-in-body",
            format!(
                "Found {} meta element{} incorrectly placed in document body",
                issues.len(),
                if issues.len() > 1 { "s" } else { "" }
            ),
            json!({"issues":issues,"impact":"A <meta> element only takes effect inside <head>, so these signals are lost","recommendation":"Move all meta tags, title, and canonical link to the <head> section. Check for HTML template errors or dynamic rendering issues."}),
        )
    }
}
fn mime(ctx: &Context) -> Value {
    let Some(ct) = ctx.header("content-type") else {
        return fail(
            "content-mime-type",
            "Missing Content-Type header",
            json!({"header":Value::Null,"recommendation":"Configure your server to send the Content-Type header with every response","impact":"Missing Content-Type can cause browsers to misinterpret the document type"}),
        );
    };
    let low = ct.to_lowercase();
    let parts: Vec<_> = low.split(';').map(str::trim).collect();
    let mime = parts[0];
    if !matches!(mime, "text/html" | "application/xhtml+xml") {
        return fail(
            "content-mime-type",
            format!("Incorrect MIME type: {mime}"),
            json!({"header":ct,"mimeType":mime,"expectedMimeTypes":["text/html","application/xhtml+xml"],"recommendation":"HTML pages should be served with text/html or application/xhtml+xml MIME type","impact":"Incorrect MIME types can break page rendering and confuse search engine crawlers"}),
        );
    }
    let header = parts
        .iter()
        .skip(1)
        .filter_map(|parameter| parameter.split_once('='))
        .find_map(|(key, value)| {
            let value = value.trim();
            (key.trim() == "charset" && !value.trim_matches(['"', '\'']).trim().is_empty())
                .then_some(value)
        });
    let meta = if header.is_none()
        && ctx.has("head meta[charset],head meta[http-equiv='content-type' i]")
    {
        let bytes = &ctx.html.as_bytes()[..ctx.html.len().min(1024)];
        let head = String::from_utf8_lossy(bytes);
        re("(?i)<meta\\b[^>]*>").find_iter(&head).find_map(|m| {
            re("(?i)charset\\s*=\\s*[\"']?\\s*([\\w.:-]+)")
                .captures(m.as_str())
                .map(|c| c[1].to_owned())
        })
    } else {
        None
    };
    let Some(charset) = header.or(meta.as_deref()) else {
        return warn(
            "content-mime-type",
            "Content-Type header missing charset specification",
            json!({"header":ct,"mimeType":mime,"charset":Value::Null,"recommendation":"Add charset=utf-8 to Content-Type header: \"text/html; charset=utf-8\"","impact":"Missing charset can cause character encoding issues for international content"}),
        );
    };
    let source = if header.is_some() { "header" } else { "meta" };
    let mut d = json!({"header":ct,"mimeType":mime,"charset":charset,"charsetSource":source});
    if !["utf-8", "utf8"].contains(&charset.replace(['\'', '"'], "").to_lowercase().as_str()) {
        d["recommendation"] =
            json!("Use UTF-8 encoding for maximum compatibility: \"text/html; charset=utf-8\"");
        d["impact"] = json!("Non-UTF-8 charsets may cause display issues with special characters");
        warn(
            "content-mime-type",
            format!("Non-UTF-8 charset detected: {charset}"),
            d,
        )
    } else {
        pass(
            "content-mime-type",
            if source == "meta" {
                "Content-Type is correct; UTF-8 is declared by <meta> within the first 1,024 bytes"
            } else {
                "Content-Type header is correctly configured"
            },
            d,
        )
    }
}
fn visible_chunks(ctx: &Context) -> Vec<&str> {
    static SKIP: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse("script,style,noscript,textarea,svg,template,pre,code").unwrap()
    });
    static PARENTS: LazyLock<Selector> = LazyLock::new(|| Selector::parse("body,body *").unwrap());
    let mut chunks: Vec<&str> = vec![];
    for parent in ctx.document.select(&PARENTS) {
        if SKIP.matches(&parent)
            || parent
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|e| SKIP.matches(&e))
        {
            continue;
        }
        for child in parent.children() {
            if let Some(t) = child.value().as_text()
                && !t.trim().is_empty()
            {
                chunks.push(t)
            }
        }
    }
    chunks
}
fn shipped_text(ctx: &Context) -> Vec<Value> {
    static EXCLUDED: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse(
            "script,style,noscript,svg,template,nav,[role=navigation],[role=dialog],[role=menu]",
        )
        .unwrap()
    });
    let chunks = visible_chunks(ctx);
    let mut out = vec![];
    let mojibake =
        re("â€[\u{0098}-\u{009D}ŒœŸ˜‘’“”™]|Ã[\u{00A0}-\u{00FF}]|Â[\u{00A0}-\u{00BF}]|ï¿½|�");
    let samples: Vec<_> = chunks
        .iter()
        .filter(|s| mojibake.is_match(s))
        .take(3)
        .map(|s| truncate(&s.split_whitespace().collect::<Vec<_>>().join(" "), 120))
        .collect();
    out.push(if samples.is_empty(){pass("content-mojibake","No mojibake in visible text",json!({"samples":[]}))}else{fail("content-mojibake",format!("Visible text contains encoding corruption ({} sample{})",samples.len(),if samples.len()==1{""}else{"s"}),json!({"samples":samples,"recommendation":"Serve the HTML as UTF-8 and re-save the source as UTF-8. Typical corruption is a curly quote or accented letter decoded as Latin-1."}))});
    static MARKUP: LazyLock<[Regex; 4]> = LazyLock::new(|| {
        [
            r"\*\*[^*\n]{1,120}\*\*",
            r"__[^_\n]{1,120}__",
            r"\[[^\]\n]{1,120}\]\((?:https?://|/)[^)\s]+\)",
            r"!\[[^\]]*\]\([^)\s]+\)",
        ]
        .map(|pattern| Regex::new(pattern).unwrap())
    });
    let samples: Vec<_> = chunks
        .iter()
        .filter_map(|s| {
            MARKUP
                .iter()
                .find_map(|pattern| pattern.find(s).map(|m| m.as_str().to_owned()))
        })
        .take(3)
        .collect();
    out.push(if samples.is_empty(){pass("content-unrendered-markup","No unrendered Markdown in visible text",json!({"samples":[]}))}else{warn("content-unrendered-markup",format!("Visible text contains unrendered Markdown: {}",samples.join("; ")),json!({"samples":samples,"recommendation":"Render the field as HTML before publishing, or stop storing Markdown in a plain-text slot."}))});
    static TEMPLATE: LazyLock<[Regex; 4]> = LazyLock::new(|| {
        [
            r"\{\{[^{}]{1,80}\}\}",
            r"\{%[^%]{1,80}%\}",
            r"(?s)<%.{1,80}%>",
            r"\[object Object\]",
        ]
        .map(|pattern| Regex::new(pattern).unwrap())
    });
    let templates: Vec<_> = chunks
        .iter()
        .filter_map(|s| {
            TEMPLATE
                .iter()
                .find_map(|pattern| pattern.find(s).map(|m| m.as_str().to_owned()))
        })
        .take(3)
        .collect();
    static NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:TODO|FIXME)\s*:").unwrap());
    let notes: Vec<_> = chunks
        .iter()
        .filter(|s| NOTE.is_match(s))
        .take(3)
        .map(|s| truncate(&s.split_whitespace().collect::<Vec<_>>().join(" "), 80))
        .collect();
    out.push(if !templates.is_empty(){fail("content-placeholder-text",format!("Visible text contains unrendered template syntax: {}",templates.join("; ")),json!({"templates":templates,"notes":notes,"recommendation":"Render the template before the page is served. A visitor should not see {{ }}, {% %}, or [object Object]."}))}else if !notes.is_empty(){warn("content-placeholder-text",format!("Visible text contains author notes: {}",notes.join("; ")),json!({"templates":templates,"notes":notes,"recommendation":"Remove TODO and FIXME notes from published copy."}))}else{pass("content-placeholder-text","No template leftovers or author notes in visible text",json!({"templates":[],"notes":[]}))});
    let measured_at = ctx
        .now
        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
        .unwrap_or_else(jiff::Timestamp::now);
    let year = i32::from(jiff::tz::Offset::UTC.to_datetime(measured_at).year());
    let footer = ctx
        .select("footer,[role=contentinfo]")
        .iter()
        .map(|e| text(*e))
        .collect::<String>();
    let years: Vec<i32> = re(r"(?i)(?:©|\(c\)|copyright)\s*(\d{4})(?:\s*[-–—]\s*(\d{4}))?")
        .captures_iter(&footer)
        .filter_map(|m| m.get(2).or(m.get(1))?.as_str().parse().ok())
        .collect();
    let stale: Vec<_> = years
        .iter()
        .filter(|y| **y < year)
        .map(|y| y.to_string())
        .collect();
    out.push(if years.is_empty(){pass("content-stale-copyright","No footer copyright year to compare",json!({"currentYear":year,"years":[]}))}else if stale.is_empty(){pass("content-stale-copyright",format!("Footer copyright year is current ({year})"),json!({"currentYear":year,"years":years}))}else{warn("content-stale-copyright",format!("Footer copyright year {} is behind {year}",stale.join(", ")),json!({"currentYear":year,"years":years,"recommendation":format!("Update the footer copyright to {year}.")}))});
    out.push(dates(ctx));
    let hidden = re(
        r"(?i)display\s*:\s*none|visibility\s*:\s*hidden|font-size\s*:\s*0(?:[^.\d]|$)|text-indent\s*:\s*-\d{3,}px|opacity\s*:\s*0(?:\.0+)?(?:[^.\d]|$)",
    );
    let exempt = re(
        r"(?i)(?:^|\s)(?:sr-only|visually-hidden|screen-reader-text|screen-reader-only|visuallyhidden)(?:\s|$)|cookie|consent|gdpr|banner|modal|dialog|popup|drawer|offcanvas|submenu",
    );
    let mut samples = vec![];
    for e in ctx.select("[style]") {
        if samples.len() >= 3 {
            break;
        }
        if !hidden.is_match(e.value().attr("style").unwrap_or("")) {
            continue;
        }
        if ["script", "style", "noscript", "svg", "template", "nav"].contains(&e.value().name())
            || inside(e, &EXCLUDED)
        {
            continue;
        }
        if e.ancestors()
            .filter_map(ElementRef::wrap)
            .any(|p| hidden.is_match(p.value().attr("style").unwrap_or("")))
        {
            continue;
        }
        if exempt.is_match(&format!(
            "{} {}",
            e.value().attr("class").unwrap_or(""),
            e.value().attr("id").unwrap_or("")
        )) {
            continue;
        }
        let s = text(e).split_whitespace().collect::<Vec<_>>().join(" ");
        if length(&s) >= 80 {
            samples.push(truncate(&s, 120));
        }
    }
    out.push(if samples.is_empty(){pass("content-hidden-text","No long text hidden with an inline style",json!({"samples":[]}))}else{warn("content-hidden-text",format!("{} block(s) of text are hidden with an inline style",samples.len()),json!({"samples":samples,"recommendation":"Remove text that is hidden from visitors. Screen-reader text should use a dedicated class such as sr-only, which this rule ignores."}))});
    out
}
fn dates(ctx: &Context) -> Value {
    let year_of = |s: &str| {
        re(r"\b(?:19|20)\d{2}\b")
            .find(s)
            .and_then(|m| m.as_str().parse::<i32>().ok())
    };
    let published = items(ctx)
        .iter()
        .find_map(|i| i.data["datePublished"].as_str().and_then(year_of));
    let mut time = vec![];
    for e in ctx.select("time[datetime]") {
        if let Some(y) = e.value().attr("datetime").and_then(year_of)
            && !time.contains(&y)
        {
            time.push(y)
        }
    }
    let url_year = re(r"/(20\d{2})(?:/|$)")
        .captures(ctx.url.path())
        .and_then(|m| m[1].parse::<i32>().ok());
    let mut sources = vec![];
    if let Some(y) = published {
        sources.push(json!({"name":"schema datePublished","year":y}))
    }
    for y in &time {
        sources.push(json!({"name":"time datetime","year":y}))
    }
    if let Some(y) = url_year {
        sources.push(json!({"name":"URL path","year":y}))
    }
    let mut conflicts = vec![];
    let joined = time
        .iter()
        .map(|y| y.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    if let Some(p) = published {
        if !time.is_empty() && !time.contains(&p) {
            conflicts.push(format!(
                "schema datePublished {p} is not among visible time years {joined}"
            ))
        }
        if let Some(u) = url_year
            && p != u
        {
            conflicts.push(format!(
                "schema datePublished {p} disagrees with URL year {u}"
            ))
        }
    }
    if let Some(u) = url_year
        && !time.is_empty()
        && !time.contains(&u)
    {
        conflicts.push(format!(
            "URL year {u} is not among visible time years {joined}"
        ))
    }
    if conflicts.is_empty() {
        pass(
            "content-date-agreement",
            if sources.is_empty() {
                "No published-date sources to compare"
            } else {
                "Published date sources agree"
            },
            json!({"sources":sources}),
        )
    } else {
        warn(
            "content-date-agreement",
            conflicts.join("; "),
            json!({"sources":sources,"recommendation":"Make datePublished, the visible time element, and the year in the URL the same published year. Keep dateModified separate."}),
        )
    }
}
fn cross_page(ctx: &Context, desc: &str, h1: &str, body: &str) -> Vec<Value> {
    let mut out = vec![];
    if desc.is_empty() {
        out.push(not_measured(
            "content-duplicate-description",
            "There is no meta description to compare.",
            json!({"description": Value::Null}),
            "not-applicable",
        ));
    } else if ctx.peer_count() == 0 {
        out.push(not_measured(
            "content-duplicate-description",
            "Description uniqueness needs other pages to compare against - run with --crawl",
            Value::Null,
            "needs-crawl",
        ));
    } else {
        let urls = other_pages(
            ctx,
            "content-duplicate-description",
            &normalize(desc),
            |p| {
                normalize(
                    &p.attr("meta[name=description]", "content")
                        .unwrap_or_default(),
                )
            },
        );
        let len = length(desc);
        let mut details = json!({"description":desc,"length":len,"url":ctx.url.as_str()});
        if urls.count == 0 {
            out.push(pass(
                "content-duplicate-description",
                "Meta description is unique among the compared pages",
                details,
            ));
        } else {
            details["duplicateUrls"] = urls.evidence();
            details["duplicateCount"] = json!(urls.count);
            details["recommendation"] =
                json!("Write a distinct description for each matching URL.");
            out.push(warn(
                "content-duplicate-description",
                format!("Duplicate description found on {} pages", urls.count + 1),
                details,
            ));
        }
    }
    let nfc = ComposingNormalizerBorrowed::new_nfc();
    let main = nfc.normalize(body);
    let comparable = main.graphemes(true).take(50).count() == 50;
    // Keep the existing NFC comparison key before scoring excludes canonicalized
    // copies. Neither the key nor the body is published in the inventory.
    if comparable && !ctx.private_response() {
        use sha2::{Digest, Sha256};
        ctx.comparable_text
            .set(Some(Sha256::digest(main.as_bytes()).into()));
    }
    if ctx.peer_count() == 0 {
        for (id, msg) in [
            (
                "content-duplicate-exact",
                "Duplicate content detection needs other pages to compare against - run with --crawl",
            ),
            (
                "content-duplicate-near",
                "Near-duplicate detection needs other pages to compare against - run with --crawl",
            ),
            (
                "content-duplicate-h1",
                "Cross-page H1 comparison needs the crawl page inventory - run with --crawl to build it",
            ),
        ] {
            out.push(not_measured(id, msg, Value::Null, "needs-crawl"));
        }
    } else {
        let mut d = json!({"url":ctx.url.as_str()});
        if !comparable {
            d["reason"] = json!("skipped");
            out.push(not_measured(
                "content-duplicate-exact",
                "Page has insufficient content for duplicate detection",
                d,
                "not-compared",
            ));
        } else {
            let urls = other_pages(ctx, "content-duplicate-exact", &main, |page| {
                nfc.normalize(&page.body_text()).into_owned()
            });
            if urls.count == 0 {
                out.push(pass(
                    "content-duplicate-exact",
                    "No exact duplicates detected in the comparable crawled pages",
                    d,
                ));
            } else {
                d["duplicateOf"] = json!(urls.urls[0]);
                d["duplicateCount"] = json!(urls.count);
                d["duplicateUrls"] = urls.evidence();
                d["impact"] = json!(
                    "Multiple URLs carry identical collected text. Review whether they should be consolidated."
                );
                d["recommendation"] = json!(
                    "Where duplicates are unintentional, select a preferred URL and align relevant canonical or redirect signals."
                );
                out.push(fail(
                    "content-duplicate-exact",
                    format!(
                        "Exact duplicate content detected on {} pages (matches {})",
                        urls.count + 1,
                        urls.urls[0]
                    ),
                    d,
                ));
            }
        }
        if ctx.rule_enabled("content-duplicate-near") {
            out.push(near(ctx));
        }
        if h1.is_empty() {
            out.push(not_measured(
                "content-duplicate-h1",
                "No H1 text recorded for this page in the crawl data",
                Value::Null,
                "not-applicable",
            ));
        } else {
            let nfc = ComposingNormalizerBorrowed::new_nfc();
            let urls = other_pages(ctx, "content-duplicate-h1", &nfc.normalize(h1), |p| {
                nfc.normalize(&p.text("h1")).into_owned()
            });
            let mut d = json!({"url":ctx.url.as_str(),"h1":h1,"pagesCrawled":ctx.peer_count()});
            if urls.count != 0 {
                d["duplicateCount"] = json!(urls.count);
                d["duplicateUrls"] = urls.evidence();
                d["impact"] = json!(
                    "Identical H1s across pages suggest templated or duplicated content and blur the topical difference between URLs."
                );
                d["recommendation"] =
                    json!("Give each page a unique H1 that reflects its specific topic.");
                out.push(warn(
                    "content-duplicate-h1",
                    format!(
                        "This page's H1 is identical to {} other crawled page(s)",
                        urls.count
                    ),
                    d,
                ));
            } else {
                out.push(pass(
                    "content-duplicate-h1",
                    "This page's H1 is unique across the crawled pages",
                    d,
                ));
            }
        }
    }
    for r in &mut out {
        let id = r["ruleId"].as_str().unwrap_or("").to_owned();
        if id == "content-duplicate-near" {
            continue;
        }
        if let Some(reason) = own_eligibility(ctx, &id) {
            if id == "content-duplicate-description" && !desc.is_empty() {
                *r = not_measured(
                    &id,
                    format!("Not compared: {reason}"),
                    json!({"description":desc}),
                    "not-compared",
                );
            } else if id == "content-duplicate-exact" {
                *r = not_measured(
                    &id,
                    format!("Not compared: {reason}"),
                    Value::Null,
                    "not-compared",
                );
            } else if id == "content-duplicate-h1" && !h1.is_empty() {
                *r = not_measured(
                    &id,
                    format!("Not compared: {reason}"),
                    json!({"h1":h1}),
                    "not-compared",
                );
            }
        }
    }
    out
}
fn other_pages(
    ctx: &Context,
    rule_id: &str,
    own: &str,
    extract: impl Fn(&Context) -> String,
) -> crate::peers::Matches {
    use crate::peers::Comparison;
    let mode = match rule_id {
        "content-duplicate-h1" => Comparison::Heading,
        "content-duplicate-description" => Comparison::Description,
        _ => Comparison::Content,
    };
    crate::config::matching_crawl_urls(ctx, rule_id, own, mode, |page| {
        let url = page["url"].as_str()?;
        Some(extract(&Context::from_html(
            url,
            &ctx.peer_html(page).unwrap_or_default(),
        )))
    })
}
fn near(ctx: &Context) -> Value {
    let id = "content-duplicate-near";
    let options = crate::config::read_rule_options(ctx, id);
    let fail_above = options["fail_threshold"].as_f64().unwrap_or(0.8);
    let warn_above = options["warn_threshold"]
        .as_f64()
        .unwrap_or(0.6)
        .min(fail_above);
    let own_key = ctx.normalize_site_url(ctx.url.as_str());
    let fallback;
    let own_row = ctx.normalized_crawl_record(&own_key);
    let own = match own_row.as_ref() {
        Some(record) => record,
        None => {
            fallback = json!({"url":ctx.url,"html":ctx.html,"statusCode":ctx.status});
            &fallback
        }
    };
    if let Some(reason) = crate::config::page_eligibility(ctx, own, id) {
        return not_measured(
            id,
            format!("Not compared: {reason}"),
            Value::Null,
            "not-compared",
        );
    }
    let shingles = |page: &Value| -> Vec<u32> {
        page["shingles"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_u64().map(|n| n as u32))
                    .collect()
            })
            .unwrap_or_else(|| {
                near_duplicates::shingles_for_html(&ctx.peer_html(page).unwrap_or_default())
            })
    };
    if shingles(own).len() < 5 {
        return not_measured(
            id,
            "Page has insufficient content for near-duplicate detection",
            json!({"url":ctx.url,"reason":"skipped"}),
            "could-not-verify",
        );
    }
    let build = || {
        let pages = ctx
            .peer_rows()
            .take_while(|_| !ctx.fetcher.cancelled())
            .filter(|p| crate::config::page_eligibility(ctx, p, id).is_none())
            .filter_map(|p| {
                let url = p["url"].as_str()?;
                let shingles = shingles(&p);
                (shingles.len() >= 5).then(|| near_duplicates::ShingledPage {
                    url: ctx.normalize_site_url(url),
                    shingles,
                })
            });
        near_duplicates::RuleAnalysis::build(
            pages,
            warn_above,
            near_duplicates::MAX_STREAMED_PAIRS,
            near_duplicates::MAX_CANDIDATE_PAIRS,
            || ctx.fetcher.cancelled(),
        )
    };
    let matches = if let Some(cache) = ctx.crawl_links.as_ref().filter(|cache| cache.matches(ctx)) {
        let key = format!("near:{}:{warn_above}", options);
        cache
            .near_duplicates(key, build)
            .for_url(&own_key, || ctx.fetcher.cancelled())
    } else {
        build().for_url(&own_key, || ctx.fetcher.cancelled())
    };
    let matches = match matches {
        Ok(matches) => matches,
        Err((_, "interrupted")) => {
            return not_measured(
                id,
                "Near-duplicate comparison interrupted",
                json!({"url":ctx.url,"complete":false}),
                "could-not-verify",
            );
        }
        Err((candidate_pairs, budget)) => {
            let unexamined = usize::from(budget == "comparison");
            let evaluated = candidate_pairs - unexamined;
            let gap = if unexamined == 1 {
                "At least one pair remains unchecked."
            } else {
                "The last match could not be saved."
            };
            return not_measured(
                id,
                format!(
                    "Near-duplicate {budget} budget reached after {evaluated} completed comparisons. {gap}"
                ),
                json!({"url":ctx.url,"candidatePairsAtLeast":candidate_pairs,"budget":budget,
                    "evaluatedPairs":evaluated,"unevaluatedPairsAtLeast":unexamined,
                    "unretainedMatches":1-unexamined,"complete":false}),
                "could-not-verify",
            );
        }
    };
    let list = matches.first;
    let highest = list.first();
    let mut details = json!({"url":ctx.url,"highestSimilarity":highest.map(|p|(p.similarity*100.).round()/100.).unwrap_or(0.),"mostSimilarUrl":highest.map(|p|p.url.clone()),"similarUrls":list.iter().map(|p| &p.url).collect::<Vec<_>>(),"similarCount":matches.count,"thresholds":{"duplicate":fail_above,"similar":warn_above}});
    if matches.candidates > near_duplicates::MAX_CANDIDATE_PAIRS {
        details["evaluatedPairs"] = json!(matches.candidates);
        details["complete"] = json!(true);
    }
    if let Some(highest) = highest {
        if highest.similarity > fail_above {
            details["impact"] = json!(
                "Near-duplicate pages compete for the same queries, and a search engine may rank a different one than you intend"
            );
            details["recommendation"] = json!(
                "Consolidate similar pages, differentiate their content significantly, or use canonical tags to indicate the preferred version."
            );
            fail(
                id,
                format!(
                    "Near-duplicate content detected: {}% similar to {}",
                    (highest.similarity * 100.).round(),
                    highest.url
                ),
                details,
            )
        } else {
            details["impact"] =
                json!("Highly similar content may compete with itself in search rankings");
            details["recommendation"] = json!(
                "Review both pages and differentiate their content, titles, and meta descriptions to target different search intents."
            );
            warn(
                id,
                format!(
                    "Similar content detected: {}% similar to {}",
                    (highest.similarity * 100.).round(),
                    highest.url
                ),
                details,
            )
        }
    } else {
        pass(
            id,
            "No near-duplicate matches among pages with comparable text",
            details,
        )
    }
}
fn article_length(ctx: &Context, text: &str, words: Option<usize>, compared: bool) -> Value {
    const ID: &str = "content-word-count";
    // The default description budget is a scale for spotting possible excerpts,
    // not a minimum word count, quality score or ranking requirement.
    const EXCERPT: usize = 160;
    let lang = crate::context::document_language(&ctx.document);
    let characters = text.graphemes(true).count();
    let mut details = json!({"wordCount":words,"characterCount":characters,"language":lang.as_ref().map(ToString::to_string)});
    let skip = |message| not_measured(ID, message, details.clone(), "could-not-verify");
    if compared {
        return skip("See the length comparison with similar pages on this site.");
    }
    let Some(lang) = lang else {
        return skip("Length guidance needs a valid document language.");
    };
    let (script, foreign_letters) = match lang.language.as_str() {
        "fa" | "ar" => ("Arab", r"[\p{L}&&\P{Arabic}]"),
        "he" => ("Hebr", r"[\p{L}&&\P{Hebrew}]"),
        "de" | "fr" | "es" | "pt" | "tr" => ("Latn", r"[\p{L}&&\P{Latin}]"),
        "ru" => ("Cyrl", r"[\p{L}&&\P{Cyrillic}]"),
        "ja" => ("Jpan", r"[\p{L}&&[^\p{Han}\p{Hiragana}\p{Katakana}ー]]"),
        "zh" if lang.script.is_some()
            || lang
                .region
                .is_some_and(|r| matches!(r.as_str(), "CN" | "SG")) =>
        {
            ("Hans", r"[\p{L}&&\P{Han}]")
        }
        _ => return skip("No short article guidance for this language or sample."),
    };
    if lang.script.is_some_and(|s| s.as_str() != script)
        || !re(r"\p{L}").is_match(text)
        || re(foreign_letters).is_match(text)
        || !crate::context::matching_body_language(&ctx.document, lang.language.as_str())
    {
        return skip(
            "Length recorded. The text is empty, mixed or inconsistent with the declared language.",
        );
    }
    if page_kind(ctx) != "article" {
        return skip(
            "Word-based length guidance applies to English samples. The short-text check needs an article.",
        );
    }
    details["basis"] = json!("article-excerpt");
    details["maxExcerptCharacters"] = json!(EXCERPT);
    if characters <= EXCERPT {
        details["recommendation"] = json!(
            "Check that readers see the full article. Keep it short if it answers their question."
        );
        warn(
            ID,
            format!(
                "This article has {characters} characters. Check that the full text is visible."
            ),
            details,
        )
    } else {
        pass(
            ID,
            format!("Article length exceeds {EXCERPT} characters."),
            details,
        )
    }
}

fn page_kind(ctx: &Context) -> &'static str {
    static ARTICLE: LazyLock<Selector> = LazyLock::new(|| Selector::parse("article").unwrap());
    let all = items(ctx);
    let non_english = crate::context::document_language(&ctx.document)
        .is_some_and(|id| id.language.as_str() != "en");
    if non_english
        && (all.iter().any(|i| i.kind == "ContactPage")
            || re(r"(?i)/(contact|contact-us)(/|$)").is_match(ctx.url.path()))
    {
        return "other";
    }
    if all.iter().any(|i| {
        [
            "Article",
            "NewsArticle",
            "BlogPosting",
            "TechArticle",
            "ScholarlyArticle",
        ]
        .contains(&i.kind.as_str())
    }) || re("/(blog|news|articles|posts)(/|$)").is_match(&ctx.url.path().to_lowercase())
    {
        "article"
    } else if all.iter().any(|i| i.kind == "Product")
        || re("/(product|products|shop)(/|$)").is_match(&ctx.url.path().to_lowercase())
    {
        "product"
    } else if non_english && ctx.document.select(&ARTICLE).take(2).count() == 1 {
        "article"
    } else {
        "other"
    }
}
fn thin_site(ctx: &Context, words: Option<usize>) -> Value {
    if ctx.peer_count() < 4 {
        return not_measured(
            "content-thin-vs-site",
            "Comparing length with the rest of the site needs a crawl of at least four pages",
            Value::Null,
            "needs-crawl",
        );
    }
    let kind = page_kind(ctx);
    let Some(words) = words else {
        return word_segmentation_unavailable("content-thin-vs-site");
    };
    let cohort = |page: &Context| {
        let lang = crate::context::document_language(&page.document)?;
        Some(format!("{}:{}", page_kind(page), lang.language.as_str()))
    };
    let Some(key) = cohort(ctx) else {
        return not_measured(
            "content-thin-vs-site",
            "A declared language is needed to compare similar pages",
            Value::Null,
            "could-not-verify",
        );
    };
    let (samples, typical) = {
        let mut cache = ctx
            .site_analysis_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let analysis = cache
            .entry("content-length-cohorts".into())
            .or_insert_with(|| {
                site_query(ctx,|db|{
                db.execute_batch("CREATE TABLE lengths(kind TEXT,n INTEGER); CREATE INDEX by_length ON lengths(kind,n)")?;
                let mut insert=db.prepare("INSERT INTO lengths VALUES(?1,?2)")?;
                for p in ctx.peer_rows() {
                    if p["statusCode"]
                        .as_u64()
                        .is_some_and(|status| !(200..300).contains(&status))
                    {
                        continue;
                    }
                    let Some(html) = ctx.peer_html(&p).filter(|html| !html.is_empty()) else {
                        continue;
                    };
                    let page =
                        Context::from_html(p["url"].as_str().unwrap_or(ctx.url.as_str()), &html);
                    if let Some(key) = cohort(&page) {
                        let text = page.main_text_with_block_boundaries();
                        if !crate::context::needs_word_dictionary(&text) {
                            insert.execute(rusqlite::params![key,text.unicode_words().count()])?;
                        }
                    }
                }
                let mut query=db.prepare("SELECT kind,size,avg(n) FROM (SELECT kind,n,row_number() OVER (PARTITION BY kind ORDER BY n) AS pos,count(*) OVER (PARTITION BY kind) AS size FROM lengths) WHERE pos IN ((size+1)/2,(size+2)/2) GROUP BY kind")?;
                let mut rows=query.query([])?;
                let mut medians=serde_json::Map::new();
                while let Some(row)=rows.next()?{
                    medians.insert(row.get(0)?,json!([row.get::<_,usize>(1)?,row.get::<_,f64>(2)?]));
                }
                Ok(Value::Object(medians))
                })
            });
        (
            analysis[key.as_str()][0].as_u64().unwrap_or_default(),
            analysis[key.as_str()][1].as_f64().unwrap_or_default(),
        )
    };
    if samples < 4 {
        return not_measured(
            "content-thin-vs-site",
            format!("Fewer than 4 {kind} pages to compare"),
            json!({"kind":kind,"words":words,"sample":samples}),
            "not-compared",
        );
    }
    let mut d = json!({"kind":kind,"words":words,"median":typical});
    if words as f64 >= typical * 0.5 {
        pass(
            "content-thin-vs-site",
            format!(
                "{words} words is within the {kind} median of {}",
                typical.round()
            ),
            d,
        )
    } else {
        d["recommendation"] = json!(format!(
            "Bring this {kind} page toward the length of the other {kind} pages, about {} words.",
            typical.round()
        ));
        warn(
            "content-thin-vs-site",
            format!(
                "{words} words is under half the {kind} median of {}",
                typical.round()
            ),
            d,
        )
    }
}
fn suffix(title: &str) -> Option<String> {
    let parts: Vec<_> = re(r"\s+[|\-–—]\s+")
        .split(title)
        .map(str::to_owned)
        .collect();
    if parts.len() < 2 {
        return None;
    }
    let tail = parts.last()?.trim();
    if (2..=40).contains(&length(tail)) {
        Some(tail.to_lowercase())
    } else {
        None
    }
}
fn title_pattern(ctx: &Context) -> Value {
    if ctx.peer_count() < 4 {
        return not_measured(
            "content-title-pattern",
            "A title template needs a crawl of at least four titled pages",
            Value::Null,
            "needs-crawl",
        );
    }
    let pattern = ctx.crawl_result("content-title-pattern-inventory", || {
        let titles = ctx
            .peer_rows()
            .filter_map(|page| page["title"].as_str().map(str::to_owned))
            .filter(|title| !title.is_empty());
        let mut total = 0;
        site_query(ctx, |db| {
            db.execute_batch(
                "CREATE TABLE suffixes(suffix TEXT PRIMARY KEY,n INTEGER) WITHOUT ROWID;",
            )?;
            let mut insert = db.prepare(
                "INSERT INTO suffixes VALUES(?1,1) ON CONFLICT(suffix) DO UPDATE SET n=n+1",
            )?;
            for title in titles {
                total += 1;
                if let Some(key) = suffix(&title) {
                    insert.execute([key])?;
                }
            }
            let (dominant, count): (Option<String>, usize) = db.query_row(
                "SELECT suffix,coalesce(max(n),0) FROM suffixes",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok(json!({"titles":total,"dominant":dominant,"count":count}))
        })
    });
    let total = pattern["titles"].as_u64().unwrap_or(0);
    if total < 4 {
        return pass(
            "content-title-pattern",
            "Fewer than four titles to infer a template",
            json!({"titles":total}),
        );
    }
    let n = pattern["count"].as_u64().unwrap_or(0);
    let Some(dominant) = pattern["dominant"]
        .as_str()
        .filter(|_| n as f64 / total as f64 >= 0.6)
    else {
        return pass(
            "content-title-pattern",
            "Titles do not share one suffix",
            json!({"titles":total}),
        );
    };
    let own = ctx.text("title:not(svg title)");
    if own.is_empty() {
        return pass(
            "content-title-pattern",
            "This page has no title to compare",
            json!({"dominant":dominant}),
        );
    }
    if suffix(&own).is_some_and(|s| s == dominant) || own.trim().to_lowercase() == dominant {
        pass(
            "content-title-pattern",
            format!("Title follows the site suffix \"{dominant}\""),
            json!({"dominant":dominant}),
        )
    } else {
        warn(
            "content-title-pattern",
            format!("Title does not use the site suffix \"{dominant}\" shared by {n} pages"),
            json!({"title":own,"dominant":dominant,"dominantCount":n,"recommendation":format!("End the title with the same separator and \"{dominant}\" the rest of the site uses, or drop the suffix everywhere.")}),
        )
    }
}

#[cfg(test)]
mod unicode_tests {
    use super::*;

    #[test]
    fn heading_length_preserves_grapheme_boundaries_and_issue_order() {
        let headings = [0, 9, 10, 70, 71].map(|n| (2, "e\u{301}".repeat(n)));
        let row = heading_length(&headings);
        let details = &row["details"];
        assert_eq!(details["tooShort"], 1);
        assert_eq!(details["tooLong"], 1);
        assert_eq!(details["issues"][0]["length"], 9);
        assert_eq!(details["issues"][1]["length"], 71);
        let mixed = [(1, "Short".into()), (2, "東京".into())];
        assert_eq!(heading_length(&mixed)["status"], "not-measured");
    }

    #[test]
    fn visible_chunks_keep_text_boundaries_and_skip_code_and_templates() {
        let ctx = Context::from_html(
            "https://example.test/",
            "<p>  First <b>next</b> last </p><pre><i>code</i></pre><template>hidden</template>",
        );
        assert_eq!(visible_chunks(&ctx), ["  First ", " last ", "next"]);
    }

    #[test]
    fn copyright_uses_the_captured_audit_time_in_milliseconds() {
        let mut context =
            Context::from_html("https://example.test/", "<footer>Copyright 2023</footer>");
        context.now = Some(1_704_067_200_000);
        let rules = shipped_text(&context);
        let copyright = rules
            .iter()
            .find(|row| row["ruleId"] == "content-stale-copyright")
            .unwrap();
        assert_eq!(copyright["details"]["currentYear"], 2024);
        assert_eq!(copyright["details"]["years"], json!([2023]));
        assert_eq!(copyright["status"], "warn");
    }

    #[test]
    fn persian_observations_keep_half_spaces_marks_numbers_and_original_words() {
        let page = Context::from_html(
            "https://example.test/",
            "<html lang=fa-IR><main>می‌روم، کتاب‌ها را با دِقّت می‌خوانم؛ ۱۲۳ و SEO.</main>",
        );
        let rows = run(&page);
        let count = rows
            .iter()
            .find(|r| r["ruleId"] == "content-word-count")
            .unwrap();
        assert_eq!(count["details"]["wordCount"], 9);
        assert_eq!(count["status"], "not-measured");
        let text = "من در این شهر به مدرسه می‌روم. شما چه کتابی می‌خوانید؟ ".repeat(5);
        let reading = persian_reading(&page, &text);
        assert_eq!(reading["details"]["wordCount"], 55);
        assert_eq!(reading["details"]["sentenceCount"], 10);
        assert_eq!(reading["details"]["avgWordsPerSentence"], 5.5);
        assert!(reading["details"]["score"].is_null());
        assert_eq!(reading["status"], "not-measured");
        assert!(
            persian_reading(&page, "سه کلمه کوتاه")["details"]["avgWordsPerSentence"].is_null()
        );
        let repetition = "براي برای كِتابي کتابی ".repeat(100);
        let warning = keywords(&repetition, false, true);
        assert_eq!(warning["status"], "warn");
        assert_eq!(warning["details"]["topicTermCount"], 200);
        assert_eq!(warning["details"]["topicTerm"], "کتابی");
        assert_eq!(warning["details"]["topOffenders"][0]["original"], "كِتابي");
        let terms = (0..200).map(|i| format!("کتاب{i} ")).collect::<String>();
        assert_eq!(
            keywords(&(terms + &"تهران ".repeat(10)), false, true)["status"],
            "pass"
        );
        assert_eq!(
            keywords(&"کتاب ".repeat(199), false, true)["status"],
            "not-measured"
        );
        assert!(!language::persian_text("سلام hello"));
        assert!(!language::persian_text("Москва"));
    }

    #[test]
    fn mixed_scripts_and_block_boundaries_are_counted() {
        let ctx = Context::from_html(
            "https://example.com/",
            "<html lang=fa><body><main><p>می‌روم تهران</p><p>Привет мир<br>café déjà.</p><p hidden>hidden words</p></main></body></html>",
        );
        let rules = run(&ctx);
        let rule = |id: &str| rules.iter().find(|row| row["ruleId"] == id).unwrap();
        assert_eq!(rule("content-word-count")["details"]["wordCount"], 6);
        assert_eq!(rule("content-keyword-stuffing")["status"], "not-measured");
        assert_eq!(rule("content-reading-level")["reason"], "not-applicable");
    }

    #[test]
    fn canonical_spellings_share_a_keyword_count() {
        let text = "CAFÉ café Привет می‌روم ".repeat(75);
        let details = keywords(&text, true, false)["details"].clone();
        assert_eq!(details["totalWords"], 300);
        assert_eq!(details["topicTerm"], "café");
        assert_eq!(details["topicTermCount"], 150);
        assert!(
            details["severelyOverusedWords"]
                .as_array()
                .unwrap()
                .iter()
                .any(|word| word["word"] == "می‌روم" && word["count"] == 75)
        );
    }

    #[test]
    fn borrowed_and_normalized_keywords_share_counts() {
        let text = "audit Audit AUDIT ".repeat(80);
        let result = keywords(&text, true, false);
        assert_eq!(result["details"]["topicTerm"], "audit");
        assert_eq!(result["details"]["topicTermCount"], 240);
        assert!(matches!(language::fold_arabic("کتاب"), Cow::Borrowed(_)));
        assert_eq!(language::fold_arabic("كِتاب"), "کتاب");
    }

    #[test]
    fn long_text_checks_preserve_evidence_and_order() {
        for (lang, sentence) in [
            (
                "en",
                "The web crawler visits each page and records the title. ",
            ),
            (
                "fa",
                "هر صفحه یک عنوان دارد. پیوندهای داخلی را بررسی می‌کنیم. ",
            ),
        ] {
            let html = format!(
                "<html lang={lang}><main>{}</main></html>",
                sentence.repeat(400)
            );
            let page = Context::from_html("https://example.test/", &html);
            let main = page.main_text_with_block_boundaries();
            let results = run(&page);
            assert_eq!(results[1]["ruleId"], "content-reading-level");
            assert_eq!(results[2]["ruleId"], "content-keyword-stuffing");
            let expected = if lang == "fa" {
                persian_reading(&page, &main)
            } else {
                reading(&page, &main, true)
            };
            assert_eq!(results[1], expected);
            assert_eq!(results[2], keywords(&main, lang == "en", lang == "fa"));
        }
    }

    #[test]
    fn readability_requires_english_and_enough_words() {
        let assess = |ctx: &Context, text: &str| reading(ctx, text, english_sample(ctx, text));
        let page =
            |lang: &str| Context::from_html("https://example.com/", &format!("<html {lang}>"));
        let sample = "The street is busy. I will go home tonight. ".repeat(12);
        assert!(assess(&page("lang=en-GB"), &sample)["details"]["score"].is_number());
        assert_eq!(
            assess(&page("lang=en"), "Too short.")["status"],
            "not-measured"
        );
        assert_eq!(
            assess(&page("lang=ru"), &sample)["reason"],
            "not-applicable"
        );
        assert_eq!(assess(&page(""), &sample)["reason"], "could-not-verify");
    }

    #[test]
    fn readability_skips_an_english_page_without_visible_text() {
        let ctx = Context::from_html(
            "https://example.com/",
            "<html lang=en><body><div id=root></div><script>document.title = 'Ready';</script></body></html>",
        );
        let rules = run(&ctx);
        let result = rules
            .iter()
            .find(|row| row["ruleId"] == "content-reading-level")
            .unwrap();
        assert_eq!(result["status"], "not-measured");
        assert_eq!(result["reason"], "not-applicable");
        assert_eq!(result["details"]["wordCount"], 0);
        assert_eq!(result["details"]["sentenceCount"], 1);
    }

    #[test]
    fn description_on_another_fragment_of_the_same_page_is_not_a_duplicate() {
        let html = r#"<meta name="description" content="Shared text">"#;
        let mut ctx = Context::from_html("https://example.test/a", html);
        ctx.site_pages = vec![
            json!({"url":"https://example.test/a#top","html":html,"statusCode":200}),
            json!({"url":"https://example.test/b","html":"<title>Other</title>","statusCode":200}),
        ]
        .into();
        let result = cross_page(&ctx, "Shared text", "", "").remove(0);
        assert_eq!(result["ruleId"], "content-duplicate-description");
        assert_eq!(result["status"], "pass");
    }

    #[test]
    fn short_article_review_uses_graphemes_and_preserves_word_evidence() {
        for (lang, text) in [
            ("fa-IR", "می‌روم خانه."),
            ("ar", "نص قصير."),
            ("he", "טקסט קצר."),
            ("de", "Kurzer Text."),
            ("fr", "Texte court."),
            ("es", "Texto breve."),
            ("pt-BR", "Texto curto."),
            ("tr", "Kısa yazı."),
            ("ru", "Краткий текст."),
            ("zh-Hans", "这是一篇短文。"),
            ("zh-CN", "页面内容。"),
            ("ja", "短いページです。"),
        ] {
            for (copies, expected) in [(1, "warn"), (50, "pass")] {
                let article = vec![text; copies].join(" ");
                let page = Context::from_html(
                    "https://example.test/",
                    &format!("<html lang='{lang}'><article>{article}</article>"),
                );
                let row = run(&page).remove(0);
                assert_eq!(row["status"], expected, "{lang}: {row}");
                assert_eq!(row["details"]["basis"], "article-excerpt");
                assert_eq!(
                    row["details"]["characterCount"],
                    article.graphemes(true).count()
                );
                if lang.starts_with("zh") || lang == "ja" {
                    assert!(row["details"]["wordCount"].is_null());
                } else {
                    assert_eq!(row["details"]["wordCount"], 2 * copies);
                }
            }
        }
    }

    #[test]
    fn short_article_review_skips_contact_pages_and_ambiguous_evidence() {
        for (path, lang, text) in [
            ("contact", "fa", "تماس با ما"),
            ("blog/contact", "fa", "تماس با ما"),
            ("post", "fa", "نوشته English"),
            ("post", "es", "Москва"),
            ("post", "es", "<span lang=en>English</span>"),
            ("post", "zh-Hant", "內容"),
            ("post", "ja", "1234"),
            ("post", "ru", ""),
            ("post", "und", "Unclear"),
            ("post", "it", "Buongiorno"),
        ] {
            let ctx = Context::from_html(
                &format!("https://example.test/{path}"),
                &format!("<html lang='{lang}'><article>{text}</article>"),
            );
            let row = run(&ctx).remove(0);
            assert_eq!(row["status"], "not-measured", "{lang}: {row}");
            assert!(row["details"]["basis"].is_null());
        }
    }

    #[test]
    fn short_article_review_yields_to_a_comparable_site_sample() {
        for (pages, expected) in [
            (3, ("warn", "not-measured")),
            (4, ("not-measured", "warn")),
            (5, ("not-measured", "warn")),
        ] {
            let mut ctx = Context::from_html(
                "https://example.test/articles/0",
                "<html lang=fa><p>می‌روم خانه</p>",
            );
            ctx.site_pages = (0..pages).map(|i| json!({
                "url": format!("https://example.test/articles/{i}"),
                "statusCode": 200,
                "html": if i==0 { "<html lang=fa><p>می‌روم خانه</p>" } else { "<html lang=fa><p>من امروز به خانه خود می‌روم.</p>" }
            })).collect::<Vec<_>>().into();
            let rows = run(&ctx);
            assert_eq!(rows[0]["status"], expected.0);
            assert_eq!(rows[0]["details"]["wordCount"], 2);
            assert_eq!(
                rows.iter()
                    .find(|row| row["ruleId"] == "content-thin-vs-site")
                    .unwrap()["status"],
                expected.1
            );
            ctx.active_rule_ids = Some(["content-word-count".to_string()].into());
            assert_eq!(run(&ctx)[0]["status"], "warn");
        }
    }

    #[test]
    fn site_median_uses_the_same_word_boundaries() {
        let mut ctx = Context::from_html(
            "https://example.com/blog/own",
            "<html lang=fa><p>می‌روم خانه</p>",
        );
        ctx.site_pages = (0..4)
            .map(|i| {
                json!({
                    "url":format!("https://example.com/blog/{i}"),
                    "html":"<html lang=fa><p>می‌روم</p><p>Привет мир café déjà</p>",
                    "statusCode":200,
                })
            })
            .collect::<Vec<_>>()
            .into();
        let result = run(&ctx)
            .into_iter()
            .find(|row| row["ruleId"] == "content-thin-vs-site")
            .unwrap();
        assert_eq!(result["status"], "warn");
        assert_eq!(result["details"]["words"], 2);
        assert_eq!(result["details"]["median"], 5.0);
    }
}

pub(crate) fn draft(input: &Value) -> Result<Value, &'static str> {
    let text = input["text"]
        .as_str()
        .filter(|v| !v.trim().is_empty() && v.len() <= 128000 && v.encode_utf16().count() <= 32000)
        .ok_or("Enter up to 32,000 characters.")?;
    let lang = input["language"]
        .as_str()
        .filter(|s| matches!(*s, "en" | "fa" | "und"))
        .ok_or("Select a language.")?;
    let ctx = Context::from_html(
        "https://draft.invalid/",
        &format!("<html lang='{lang}'><body></body></html>"),
    );
    let en = english_sample(&ctx, text);
    let fa = lang == "fa" && language::persian_text(text);
    let words: Vec<_> = text.unicode_word_indices().collect();
    let mut groups = Vec::new();
    for size in 1..=3 {
        let mut counts = HashMap::new();
        for window in words.windows(size) {
            let key = window
                .iter()
                .map(|(_, word)| word.to_lowercase())
                .collect::<Vec<_>>()
                .join(" ");
            let (last, word) = window[size - 1];
            counts
                .entry(key)
                .or_insert((0usize, window[0].0, last + word.len()))
                .0 += 1;
        }
        let mut ranked = counts.into_values().collect::<Vec<_>>();
        ranked.sort_unstable_by_key(|&(count, start, _)| (std::cmp::Reverse(count), start));
        let items = ranked
            .into_iter()
            .take(20)
            .map(|(count, start, end)| {
                json!({"example":&text[start..end],"count":count,
            "start":text[..start].encode_utf16().count(),"end":text[..end].encode_utf16().count()})
            })
            .collect::<Vec<_>>();
        groups.push(json!({"total":(words.len()+1).saturating_sub(size),"items":items}));
    }
    let reading = if fa {
        persian_reading(&ctx, text)
    } else {
        reading(&ctx, text, en)
    };
    Ok(json!({"words":words.len(),"checks":[reading,keywords(text,en,fa)],"groups":groups}))
}
#[test]
fn draft_keeps_original_script() {
    let result = draft(&json!({"text":"می‌روم خانه می‌روم خانه","language":"fa"})).unwrap();
    assert_eq!(result["groups"][1]["items"][0]["example"], "می‌روم خانه");
    assert_eq!(result["groups"][1]["items"][0]["count"], 2);
    assert!(draft(&json!({"text":" "})).is_err());
    assert!(draft(&json!({"text":"a".repeat(32001),"language":"en"})).is_err());
}
