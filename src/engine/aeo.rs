use crate::context::{Context, normalize_whitespace, validate_url};
use scraper::{ElementRef, Html, Selector};
use serde_json::{Value, json};
use std::collections::HashSet;
use unicode_segmentation::UnicodeSegmentation;

fn terms(text: &str, language: &str) -> Vec<String> {
    const ENGLISH: &[&str] = &[
        "a", "an", "and", "are", "can", "did", "do", "does", "for", "how", "i", "in", "is", "its",
        "it", "of", "on", "or", "the", "to", "was", "what", "when", "where", "which", "who", "why",
        "will", "with", "you", "your",
    ];
    const PERSIAN: &[&str] = &[
        "از",
        "است",
        "به",
        "در",
        "را",
        "و",
        "که",
        "چه",
        "چرا",
        "چطور",
        "چگونه",
        "کدام",
        "آیا",
    ];
    let mut text = if language == "tr" || language == "az" {
        crate::context::fold_text(&text.replace('I', "ı").replace('İ', "i"))
    } else {
        crate::context::fold_text(text)
    };
    let stop = match language {
        "en" => ENGLISH,
        "fa" => {
            text = text.replace('ي', "ی").replace('ك', "ک");
            PERSIAN
        }
        _ => &[],
    };
    let mut seen = HashSet::new();
    text.unicode_words()
        .filter(|t| !stop.contains(t) && seen.insert(*t))
        .map(str::to_owned)
        .collect()
}

pub(super) fn assess(question: &str, page_url: &str, page: Option<&Context>) -> Value {
    let mut report = json!({"question":question.trim(),"pageUrl":page_url,"state":"unavailable",
        "method":"Local text matching on the audited page","passage":null,"missing":[],"sources":[]});
    let Some(page) = page else {
        report["reason"] = json!("The requested page could not be read.");
        return report;
    };
    let url = page.document_url();
    report["evidenceUrl"] = json!(url.as_str());
    let rendered = page.rendered_html.as_deref().map(Html::parse_document);
    let document = rendered.as_ref().unwrap_or(&page.document);
    let blocks = Selector::parse("h1,h2,h3,h4,h5,h6,summary,dt,p,dd,li,blockquote").unwrap();
    let invisible = Selector::parse("nav,footer,aside,script,style,noscript,template,[hidden],[aria-hidden=true],[role=navigation],[role=banner],[role=contentinfo],body > header").unwrap();
    let anchor = Selector::parse("a[href]").unwrap();
    let language = crate::context::document_language(document);
    let primary_language = language.as_ref().map_or("", |id| id.language.as_str());
    if crate::context::needs_word_dictionary(question) {
        report["reason"] = json!("Reliable word segmentation is unavailable for this question.");
        return report;
    }
    let wanted = terms(question, primary_language);
    let compound = question.matches(['?', '؟', '？']).count() > 1
        || question.unicode_words().any(|word| match primary_language {
            "en" => ["and", "or"].contains(&word),
            "fa" => ["و", "یا"].contains(&word),
            _ => false,
        });
    let mut question_heading = false;
    let mut saw_text = false;
    let mut best = None;
    let mut best_rank = (false, 0, 0);
    for element in document.select(&blocks) {
        if invisible.matches(&element)
            || element
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|e| invisible.matches(&e))
        {
            continue;
        }
        let quote = normalize_whitespace(&element.text().collect::<String>());
        if quote.is_empty() {
            continue;
        }
        let language = crate::context::declared_language(element);
        let passage_language = language.as_ref().map_or("", |id| id.language.as_str());
        if crate::context::needs_word_dictionary(&quote) {
            question_heading = false;
            saw_text = true;
            continue;
        }
        let tag = element.value().name();
        if tag.starts_with('h') || matches!(tag, "dt" | "summary") {
            question_heading =
                passage_language == primary_language && terms(&quote, passage_language) == wanted;
            continue;
        }
        saw_text = true;
        let follows_question = std::mem::take(&mut question_heading);
        let passage: String = quote.graphemes(true).take(800).collect();
        let evidence = terms(&passage, passage_language);
        if wanted.is_empty() || evidence.iter().all(|term| wanted.contains(term)) {
            continue;
        }
        let in_quote = wanted.iter().filter(|term| evidence.contains(term)).count();
        let short_answer = follows_question
            && !compound
            && (passage.chars().next().is_some_and(char::is_numeric)
                || evidence.first().is_some_and(|word| match passage_language {
                    "en" => matches!(word.as_str(), "yes" | "no"),
                    "fa" => matches!(word.as_str(), "بله" | "خیر"),
                    _ => false,
                }));
        let missing: Vec<_> = wanted
            .iter()
            .filter(|term| !short_answer && !evidence.contains(term))
            .collect();
        let covered = wanted.len() - missing.len();
        let rank = (missing.is_empty(), covered, in_quote);
        if rank <= best_rank || covered == 0 {
            continue;
        }
        let sources: Vec<_> = element.select(&anchor)
            .filter_map(|link| {
                let target = url.join(link.value().attr("href")?).ok()?;
                validate_url(target.as_str()).ok()?;
                Some(json!({"url":target.as_str(),"label":normalize_whitespace(&link.text().collect::<String>())}))
            }).take(8).collect();
        best = Some((passage, missing, sources));
        best_rank = rank;
    }
    if let Some((passage, missing, sources)) = best {
        report["state"] = json!(if missing.is_empty() {
            "answer-found"
        } else {
            "inconclusive"
        });
        report["passage"] = json!(passage);
        report["missing"] = json!(missing);
        report["sources"] = json!(sources);
        if !missing.is_empty() {
            report["reason"] = json!("The passage covers only part of the question.");
        }
    } else if saw_text {
        report["state"] = json!("inconclusive");
        report["reason"] = json!("No passage could be matched reliably to the question.");
        report["missing"] = json!(wanted);
    } else {
        report["reason"] = json!("No readable answer passages were available on the page.");
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_matching_respects_language_and_canonical_spelling() {
        assert_eq!(terms("CAFÉ café", "fr"), ["café"]);
        assert_eq!(terms("in der Stadt", "de"), ["in", "der", "stadt"]);
        assert_eq!(terms("كتاب", "ar"), ["كتاب"]);
        assert_eq!(terms("كليد و کلید", "fa"), ["کلید"]);
        assert_eq!(terms("IŞIK ışık", "tr"), ["ışık"]);

        let url = "https://example.com/";
        let page = Context::from_html(url, "<html lang=zh-Hans><main><p>服务时间如下。</p></main>");
        let result = assess("什么时候营业？", url, Some(&page));
        assert_eq!(result["state"], "unavailable");
        assert!(result["passage"].is_null());
    }

    #[test]
    fn only_visible_evidence_contributes_to_an_answer() {
        let url = "https://example.com/returns";
        let page = Context::from_html(
            url,
            "<html lang=en><h2>What is the return window?</h2><p>30 days after delivery.</p><p hidden>Customers pay return shipping.</p><p>The return window starts on delivery.</p>",
        );
        let complete = assess("What is the return window?", url, Some(&page));
        assert_eq!(complete["state"], "answer-found");
        let partial = assess(
            "What is the return window and who pays shipping?",
            url,
            Some(&page),
        );
        assert_eq!(partial["state"], "inconclusive");
        assert_eq!(partial["missing"], json!(["pays", "shipping"]));
        assert!(!partial["passage"].as_str().unwrap().contains("shipping"));
    }
}
