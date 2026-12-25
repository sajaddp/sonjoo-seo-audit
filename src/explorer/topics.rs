use super::*;
use std::collections::BTreeMap;

pub(super) fn rank(text: &str, lang: &str) -> Value {
    let stop = match lang
        .split('-')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "fa" => "و یا به از در که برای این آن با است را یک تا نیز می بر ها های شده",
        "en" => {
            "a an and are as at be by for from in is it of on or that the this to was with you your"
        }
        _ => return json!({"state":"Unsupported language","language":lang}),
    };
    let clipped = text.len() > 16384;
    let sample = &text[..text.floor_char_boundary(text.len().min(16384))];
    let mut phrases = BTreeMap::new();
    let mut count = 0;
    for line in sample.split(['\n', '.', ',', '،', '؟', '?', '!', ';', '؛']) {
        let words: Vec<_> = line
            .unicode_words()
            .take(2048 - count)
            .map(|w| w.to_lowercase().replace('ي', "ی").replace('ك', "ک"))
            .collect();
        count += words.len();
        for n in 2..=3 {
            for span in words.windows(n) {
                if span.iter().any(|w| {
                    w.len() > 72
                        || !w.chars().any(char::is_alphabetic)
                        || stop.split_whitespace().any(|s| s == w)
                }) {
                    continue;
                }
                let entry = phrases.entry(span.join(" ")).or_insert((0, n, line));
                entry.0 += 1;
            }
        }
        if count == 2048 {
            break;
        }
    }
    let mut ranked: Vec<_> = phrases.into_iter().collect();
    ranked.sort_by_key(|(_, (hits, n, _))| std::cmp::Reverse(hits * n));
    let mut results = Vec::new();
    if count >= 20 {
        for (phrase, (frequency, length, line)) in ranked {
            if results.iter().any(|v: &Value| {
                v["phrase"]
                    .as_str()
                    .is_some_and(|s| s.contains(&phrase) || phrase.contains(s))
            }) {
                continue;
            }
            let excerpt = line.split_whitespace().collect::<Vec<_>>().join(" ");
            let start = excerpt
                .to_lowercase()
                .replace('ي', "ی")
                .replace('ك', "ک")
                .find(&phrase)
                .unwrap_or_default()
                .saturating_sub(40);
            let start = excerpt.floor_char_boundary(start.min(excerpt.len()));
            results.push(json!({"phrase":phrase,"frequency":frequency,"importance":frequency*length,"excerpt":compact_text(&excerpt[start..],200)}));
            if results.len() == 10 {
                break;
            }
        }
    }
    json!({"language":lang,"words":count,"limited":clipped||count==2048,"state":if count<20{"Insufficient text"}else if results.is_empty(){"No phrases"}else{"Ranked"},"results":results})
}

#[test]
fn language_and_limits() {
    assert_eq!(rank("tiny example", "en")["state"], "Insufficient text");
    assert_eq!(rank("bonjour", "fr")["state"], "Unsupported language");
    let sample = "طراحی سایت حرفه‌ای. ".repeat(1200);
    let list = rank(&sample, "fa-IR");
    assert_eq!(list, rank(&sample, "fa-IR"));
    assert_eq!(list["limited"], true);
    assert!(!rows(&list["results"]).is_empty());
}
