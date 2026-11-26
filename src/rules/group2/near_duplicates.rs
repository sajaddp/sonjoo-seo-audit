//! Deterministic MinHash and locality-sensitive hashing for page similarity.
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::OnceLock,
};
pub const MAX_CANDIDATE_PAIRS: usize = 5_000_000;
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
fn fnv1a(text: &str) -> u32 {
    fnv1a_from(0x811c9dc5, text)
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
    static WORDS: OnceLock<Regex> = OnceLock::new();
    let lower = text.to_lowercase();
    let words = WORDS
        .get_or_init(|| Regex::new(r"[\p{L}\p{N}]+").unwrap())
        .find_iter(&lower)
        .take(500)
        .map(|m| m.as_str())
        .collect::<Vec<_>>();
    let mut out = words
        .windows(3)
        .map(|w| fnv1a(&w.join(" ")))
        .collect::<Vec<_>>();
    out.sort_unstable();
    out.dedup();
    out
}
pub fn minhash_signature(shingles: &[u32]) -> [u32; 128] {
    static SEEDS: OnceLock<[u32; 128]> = OnceLock::new();
    // Preserve the established signature seeds so similarity results stay stable.
    let seeds =
        SEEDS.get_or_init(|| std::array::from_fn(|i| fnv1a_from(0x862ce8b7, &i.to_string())));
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
fn add(map: &mut BTreeMap<String, Vec<SimilarPage>>, a: &str, b: &str, similarity: f64) {
    map.entry(a.into()).or_default().push(SimilarPage {
        url: b.into(),
        similarity,
    });
}
pub fn find_near_duplicates(
    mut pages: Vec<ShingledPage>,
    min_similarity: f64,
    max_candidates: usize,
) -> Analysis {
    pages.sort_by(|a, b| a.url.encode_utf16().cmp(b.url.encode_utf16()));
    let mut similar = BTreeMap::new();
    let mut exact: HashMap<Vec<u32>, usize> = HashMap::new();
    let mut reps: Vec<(ShingledPage, Vec<String>)> = vec![];
    for page in pages {
        if page.shingles.is_empty() {
            continue;
        }
        if let Some(&i) = exact.get(&page.shingles) {
            for member in &reps[i].1 {
                add(&mut similar, member, &page.url, 1.);
                add(&mut similar, &page.url, member, 1.);
            }
            reps[i].1.push(page.url);
        } else {
            exact.insert(page.shingles.clone(), reps.len());
            let url = page.url.clone();
            reps.push((page, vec![url]));
        }
    }
    let signatures = reps
        .iter()
        .map(|(p, _)| minhash_signature(&p.shingles))
        .collect::<Vec<_>>();
    let mut bucket_indices = HashMap::new();
    let mut buckets: Vec<Vec<usize>> = vec![];
    for (i, signature) in signatures.iter().enumerate() {
        for band in 0..32 {
            let o = band * 4;
            let key = [
                band as u32,
                signature[o],
                signature[o + 1],
                signature[o + 2],
                signature[o + 3],
            ];
            let index = *bucket_indices.entry(key).or_insert_with(|| {
                buckets.push(vec![]);
                buckets.len() - 1
            });
            buckets[index].push(i);
        }
    }
    let mut seen = HashSet::new();
    let mut ordered = vec![];
    let n = reps.len();
    for bucket in buckets {
        for x in 0..bucket.len() {
            for y in x + 1..bucket.len() {
                let (a, b) = (bucket[x], bucket[y]);
                let id = a.min(b) * n + a.max(b);
                if seen.insert(id) {
                    ordered.push(id);
                    if ordered.len() > max_candidates {
                        return Analysis::TooManyCandidates {
                            candidate_pairs: ordered.len(),
                        };
                    }
                }
            }
        }
    }
    for id in &ordered {
        let (a, b) = (id / n, id % n);
        let same = signatures[a]
            .iter()
            .zip(&signatures[b])
            .filter(|(a, b)| a == b)
            .count();
        if (same as f64) / 128. < 0.4 {
            continue;
        }
        let score = jaccard_sorted(&reps[a].0.shingles, &reps[b].0.shingles);
        if score < min_similarity {
            continue;
        }
        for left in &reps[a].1 {
            for right in &reps[b].1 {
                add(&mut similar, left, right, score);
                add(&mut similar, right, left, score);
            }
        }
    }
    for list in similar.values_mut() {
        list.sort_by(|a, b| {
            b.similarity
                .total_cmp(&a.similarity)
                .then_with(|| a.url.encode_utf16().cmp(b.url.encode_utf16()))
        });
    }
    Analysis::Compared {
        similar,
        candidate_pairs: ordered.len(),
    }
}
pub fn shingles_for_html(html: &str) -> Vec<u32> {
    let doc = Html::parse_document(html);
    let body = Selector::parse("body").unwrap();
    let exclude=Selector::parse("script,style,noscript,nav,footer,header,aside,[role=navigation],[role=banner],[role=contentinfo],[aria-hidden=true],.nav,.navigation,.footer,.header,.sidebar").unwrap();
    let mut text = String::new();
    for element in doc.select(&body) {
        for node in element.descendants() {
            if let Some(t) = node.value().as_text() {
                if !node
                    .ancestors()
                    .filter_map(ElementRef::wrap)
                    .any(|e| e.value().name() != "body" && exclude.matches(&e))
                {
                    text.push_str(t);
                }
            }
        }
    }
    let text = text.trim();
    if text.encode_utf16().count() < 100 {
        vec![]
    } else {
        shingle_text(text)
    }
}
