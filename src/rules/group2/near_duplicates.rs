//! Deterministic MinHash and locality-sensitive hashing for page similarity.
use regex::Regex;
use scraper::Html;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

mod compact;
pub(crate) use compact::RuleAnalysis;

// Bound scratch storage for retained matches separately from the work budget.
pub const MAX_CANDIDATE_PAIRS: usize = 5_000_000;
pub(crate) const MAX_STREAMED_PAIRS: usize = 1_250_000_000;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ShingledPage {
    pub url: String,
    pub shingles: Vec<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SimilarPage {
    pub url: String,
    pub similarity: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind")]
pub enum Analysis {
    #[serde(rename = "compared")]
    Compared {
        similar: BTreeMap<String, Vec<SimilarPage>>,
        #[serde(rename = "candidatePairs")]
        candidate_pairs: usize,
    },
    #[serde(rename = "too-many-candidates")]
    TooManyCandidates {
        #[serde(rename = "candidatePairs")]
        candidate_pairs: usize,
    },
}
fn fnv1a_from(seed: u32, text: &str) -> u32 {
    text.encode_utf16()
        .fold(seed, |h, c| (h ^ u32::from(c)).wrapping_mul(0x01000193))
}
fn mix(value: u32, seed: u32) -> u32 {
    let mut h = value ^ seed;
    h = (h ^ (h >> 16)).wrapping_mul(0x85ebca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2ae35);
    h ^ (h >> 16)
}
pub fn shingle_text(text: &str) -> Vec<u32> {
    static WORDS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{L}\p{N}][\p{L}\p{N}\p{M}\u{200c}\u{200d}]*").unwrap());
    if crate::context::needs_word_dictionary(text) {
        return Vec::new();
    }
    let lower = crate::context::fold_text(text);
    let words = WORDS
        .find_iter(&lower)
        .take(500)
        .map(|m| m.as_str())
        .collect::<Vec<_>>();
    let mut out = words
        .array_windows()
        .map(|&[a, b, c]| [a, " ", b, " ", c].into_iter().fold(0x811c9dc5, fnv1a_from))
        .collect::<Vec<_>>();
    out.sort_unstable();
    out.dedup();
    out
}
pub fn minhash_signature(shingles: &[u32]) -> [u32; 128] {
    // Preserve the established signature seeds so similarity results stay stable.
    static SEEDS: LazyLock<[u32; 128]> =
        LazyLock::new(|| std::array::from_fn(|i| fnv1a_from(0x862ce8b7, &i.to_string())));
    let seeds = LazyLock::force(&SEEDS);
    let mut out = [u32::MAX; 128];
    for &v in shingles {
        for i in 0..128 {
            out[i] = out[i].min(mix(v, seeds[i]));
        }
    }
    out
}
pub fn jaccard_sorted(a: &[u32], b: &[u32]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.;
    }
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    let union = a.len() + b.len() - shared;
    if union == 0 {
        0.
    } else {
        shared as f64 / union as f64
    }
}
pub fn try_find_near_duplicates(
    pages: Vec<ShingledPage>,
    min_similarity: f64,
    max_candidates: usize,
) -> anyhow::Result<Analysis> {
    compact::all(pages, min_similarity, max_candidates)
}
pub fn find_near_duplicates(
    pages: Vec<ShingledPage>,
    min_similarity: f64,
    max_candidates: usize,
) -> Analysis {
    try_find_near_duplicates(pages, min_similarity, max_candidates)
        .expect("writing near-duplicate index")
}
pub fn shingles_for_html(html: &str) -> Vec<u32> {
    let doc = Html::parse_document(html);
    let text = crate::context::Context::main_text_from_document(&doc);
    if text.encode_utf16().count() < 100 {
        vec![]
    } else {
        shingle_text(&text)
    }
}
