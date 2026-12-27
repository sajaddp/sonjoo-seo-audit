//! Conservative, local language evidence. A script match alone is insufficient.
use super::{group4::language_tag, not_measured, pass, warn};
use crate::context::Context;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::LazyLock,
};
use unicode_segmentation::UnicodeSegmentation;

const ID: &str = "i18n-content-language";
const MAX_CHARS: usize = 8192;
const MARKERS: [(&str, &str); 3] = [
    (
        "en",
        "the and for with you your this that are from these those into their have has they about will can which when what how our was were more than each by not of to is in on an as it we",
    ),
    (
        "fa",
        "از در به با برای این آن های یک را که است هستند تا می شود شده بود باید دارد کنید کنیم شما ما خود درباره اگر بر یا نیست همین هر بین همه اینجا نیز مانند",
    ),
    (
        "ar",
        "في من على إلى الى هذا هذه الذي التي أن إن عن ذلك مع أو بين عند عبر كما يمكن نحن هو هي هناك يتم كان بعد قبل كل أكثر خلال لكم كيف لا ما",
    ),
];

pub(super) fn fold_arabic(word: &str) -> Cow<'_, str> {
    let fold = |ch| match ch {
        'ي' | 'ى' => Some('ی'),
        'ك' => Some('ک'),
        '\u{640}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{200c}' => None,
        _ => Some(ch),
    };
    if word.chars().all(|ch| fold(ch) == Some(ch)) {
        Cow::Borrowed(word)
    } else {
        Cow::Owned(word.chars().filter_map(fold).collect())
    }
}

fn detect(sample: &str) -> (usize, Option<&'static str>) {
    // Keep each marker's original bit position for the distinct-word threshold.
    static POSITIONS: LazyLock<[HashMap<&str, usize>; 3]> = LazyLock::new(|| {
        MARKERS.map(|(_, words)| {
            words
                .split_ascii_whitespace()
                .enumerate()
                .map(|(i, w)| (w, i))
                .collect()
        })
    });
    let mut hits = [0; 3];
    let mut distinct = [0u64; 3];
    let mut words = 0;
    let mut latin = 0;
    let mut arabic = 0;
    let mut letters = 0;
    for word in sample.unicode_words().take(1000) {
        let mut has_letter = false;
        for ch in word.chars().filter(|ch| ch.is_alphabetic()) {
            has_letter = true;
            letters += 1;
            latin += usize::from(ch.is_ascii_alphabetic());
            arabic += usize::from(('\u{0600}'..='\u{06ff}').contains(&ch));
        }
        if !has_letter {
            continue;
        }
        words += 1;
        let word = word.to_ascii_lowercase();
        let folded = fold_arabic(&word);
        for (i, markers) in POSITIONS.iter().enumerate() {
            let key = if i == 1 {
                folded.as_ref()
            } else {
                word.as_str()
            };
            if let Some(&index) = markers.get(key) {
                hits[i] += 1;
                distinct[i] |= 1 << index;
            }
        }
    }
    let winner = MARKERS.iter().enumerate().find(|&(i, _)| {
        let script = if i == 0 { latin } else { arabic };
        let other = hits.iter().sum::<usize>() - hits[i];
        words >= 50
            && script * 10 >= letters * 9
            && distinct[i].count_ones() >= 5
            && hits[i] * 8 >= words
            && hits[i] >= 4 * other
    });
    (words, winner.map(|(_, (language, _))| *language))
}

pub(super) fn comparison(ctx: &Context) -> Value {
    let declared = ctx
        .document
        .root_element()
        .value()
        .attr("lang")
        .unwrap_or("")
        .trim();
    let primary = declared
        .split('-')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !MARKERS.iter().any(|(code, _)| primary == *code) || !language_tag(declared, false) {
        return not_measured(
            ID,
            "A valid English, Persian or Arabic HTML lang is required",
            Value::Null,
            "not-applicable",
        );
    }
    let mut sample = String::new();
    let mut remaining = MAX_CHARS;
    Context::visit_filtered_primary_text(
        &ctx.document,
        |e| {
            let element = e.value();
            matches!(
                element.name(),
                "code" | "pre" | "kbd" | "samp" | "form" | "svg"
            ) || element
                .attr("lang")
                .or_else(|| element.attr("xml:lang"))
                .is_some_and(|tag| {
                    !tag.trim()
                        .split('-')
                        .next()
                        .unwrap_or_default()
                        .eq_ignore_ascii_case(&primary)
                })
        },
        |fragment| {
            for ch in fragment.unwrap_or(" ").chars().take(remaining) {
                sample.push(ch);
                remaining -= 1;
            }
            remaining > 0
        },
    );
    let (words, observed) = detect(&sample);
    let mut details = json!({"declaredTag":declared, "detectedLanguage":observed, "sampleWords":words,
        "source":"original", "basis":"At least 50 words, 90% script agreement, 5 distinct markers, 1 marker per 8 words and a 4:1 lead over other languages."});
    match observed {
        None => not_measured(
            ID,
            "Too little evidence to identify one supported language in the main text",
            details,
            "could-not-verify",
        ),
        Some(code) if code == primary => pass(
            ID,
            format!("Main text agrees with lang=\"{declared}\""),
            details,
        ),
        Some(code) => {
            details["recommendation"] = json!(
                "Verify the main text with a fluent reader. Set the root lang to its primary language and mark other passages individually."
            );
            warn(
                ID,
                format!(
                    "Possible language mismatch: lang=\"{declared}\", but the main text appears to be {code} ({words} words sampled)"
                ),
                details,
            )
        }
    }
}

pub(super) fn persian_page(ctx: &Context) -> bool {
    crate::context::document_language(&ctx.document).is_some_and(|id| id.language.as_str() == "fa")
}

pub(super) fn persian_stop_word(word: &str) -> bool {
    const STOP: &str = "و یا به از برای در با تا بر را که این آن هم یک اگر اما نیز چون خود شما ما آنها است بود شد شده شود میشود هستند باشد دارد چه چگونه چرا درباره بین همه";
    static WORDS: LazyLock<HashSet<&str>> =
        LazyLock::new(|| STOP.split_ascii_whitespace().collect());
    WORDS.contains(word)
}

pub(super) fn persian_text(text: &str) -> bool {
    text.len() <= 128 * 1024
        && super::compiled_regex(r"\p{Arabic}").is_match(text)
        && !super::compiled_regex(r"[\p{L}&&\P{Arabic}]").is_match(text)
        && detect(text).1 != Some("ar")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_markers_require_distinct_words_and_keep_script_specific_forms() {
        for (code, markers) in MARKERS {
            assert_eq!(detect(&[markers; 3].join(" ")).1, Some(code));
        }
        assert_eq!(detect(&"برای برای برای ".repeat(20)).1, None);
        assert!(persian_stop_word(&fold_arabic("يك")));
        assert!(!persian_stop_word("کتاب"));
    }
}
