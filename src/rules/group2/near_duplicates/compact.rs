use super::{visit_confirmed_pairs, ShingledPage, SimilarPage};
use std::{cmp::Ordering, collections::HashMap};

const REPORTED_URLS: usize = 20;

/// The rule reports a full occurrence count and the first twenty results.
/// Keep equal-shingle pages together and evaluate each candidate cohort once.
pub(crate) struct RuleAnalysis {
    index: Result<Index, usize>,
}

pub(crate) struct RuleMatches {
    pub(crate) count: usize,
    pub(crate) first: Vec<SimilarPage>,
}

struct Index {
    urls: Vec<String>,
    cohorts: Vec<Cohort>,
    /// Ordered by (URL, cohort). Retain repeated observations of the same URL.
    memberships: Vec<(usize, usize)>,
    report_identical: bool,
}

#[derive(Default)]
struct Cohort {
    members: Vec<usize>,
    external_count: usize,
    external_first: FirstMatches,
}

#[derive(Clone, Copy)]
struct Match {
    // URL IDs follow UTF-16 lexical order.
    url: usize,
    similarity: f64,
}

impl Match {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .similarity
            .total_cmp(&self.similarity)
            .then_with(|| self.url.cmp(&other.url))
    }
}

#[derive(Default)]
struct FirstMatches(Vec<Match>);

impl FirstMatches {
    fn insert(&mut self, candidate: Match) -> bool {
        if self.0.len() == REPORTED_URLS {
            if candidate.cmp(&self.0[REPORTED_URLS - 1]) != Ordering::Less {
                return false;
            }
            self.0.pop();
        }
        let index = self
            .0
            .partition_point(|entry| entry.cmp(&candidate) != Ordering::Greater);
        self.0.insert(index, candidate);
        true
    }

    fn add_repeated(&mut self, candidate: Match, occurrences: usize) {
        for _ in 0..occurrences.min(REPORTED_URLS) {
            if !self.insert(candidate) {
                break;
            }
        }
    }
}

impl RuleAnalysis {
    pub(crate) fn build(
        mut pages: Vec<ShingledPage>,
        threshold: f64,
        max_candidates: usize,
    ) -> Self {
        pages.sort_by(|a, b| a.url.encode_utf16().cmp(b.url.encode_utf16()));
        let mut urls = Vec::new();
        let mut cohorts = Vec::new();
        let mut memberships = Vec::with_capacity(pages.len());
        let mut shingle_ids = HashMap::new();
        for ShingledPage { url, shingles } in pages {
            if shingles.is_empty() {
                continue;
            }
            if urls.last() != Some(&url) {
                urls.push(url);
            }
            let url_id = urls.len() - 1;
            let cohort = *shingle_ids.entry(shingles).or_insert_with(|| {
                cohorts.push(Cohort::default());
                cohorts.len() - 1
            });
            cohorts[cohort].members.push(url_id);
            memberships.push((url_id, cohort));
        }
        memberships.sort_unstable();
        let mut shingles = vec![&[][..]; cohorts.len()];
        for (page_shingles, &cohort) in &shingle_ids {
            shingles[cohort] = page_shingles;
        }
        let result = visit_confirmed_pairs(&shingles, threshold, max_candidates, |a, b, score| {
            // The public helper includes equality. The rule's output requires
            // strictly greater similarity.
            if score <= threshold || threshold.is_nan() {
                return;
            }
            let (left, right) = cohorts.split_at_mut(b);
            let (left, right) = (&mut left[a], &mut right[0]);
            left.add_external(&right.members, score);
            right.add_external(&left.members, score);
        });
        Self {
            index: result.map(|_| Index {
                urls,
                cohorts,
                memberships,
                report_identical: 1. > threshold,
            }),
        }
    }

    pub(crate) fn for_url(&self, url: &str) -> Result<RuleMatches, usize> {
        let index = self.index.as_ref().map_err(|&count| count)?;
        Ok(index.for_url(url))
    }
}

impl Cohort {
    fn add_external(&mut self, members: &[usize], similarity: f64) {
        self.external_count += members.len();
        for &url in members.iter().take(REPORTED_URLS) {
            if !self.external_first.insert(Match { url, similarity }) {
                break;
            }
        }
    }
}

impl Index {
    fn for_url(&self, url: &str) -> RuleMatches {
        let mut count = 0;
        let mut first = FirstMatches::default();
        if let Ok(url) = self
            .urls
            .binary_search_by(|candidate| candidate.encode_utf16().cmp(url.encode_utf16()))
        {
            let start = self.memberships.partition_point(|entry| entry.0 < url);
            let end = self.memberships.partition_point(|entry| entry.0 <= url);
            let occurrences = self.memberships[start..end].chunk_by(|a, b| a.1 == b.1);
            for occurrences in occurrences {
                let cohort = &self.cohorts[occurrences[0].1];
                count += cohort.external_count * occurrences.len();
                for &candidate in &cohort.external_first.0 {
                    first.add_repeated(candidate, occurrences.len());
                }
                if self.report_identical {
                    count += (cohort.members.len() - 1) * occurrences.len();
                    // Each matching original page excludes its own occurrence.
                    // Other observations with the same normalized URL remain.
                    let mut excluded = false;
                    let members = cohort.members.iter().copied().filter(|&member| {
                        if member == url && !excluded {
                            excluded = true;
                            return false;
                        }
                        true
                    });
                    for member in members.take(REPORTED_URLS) {
                        first.add_repeated(
                            Match {
                                url: member,
                                similarity: 1.,
                            },
                            occurrences.len(),
                        );
                    }
                }
            }
        }
        RuleMatches {
            count,
            first: first
                .0
                .into_iter()
                .map(|entry| SimilarPage {
                    url: self.urls[entry.url].clone(),
                    similarity: entry.similarity,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::group2::near_duplicates::{find_near_duplicates, Analysis};

    #[test]
    fn compact_results_keep_duplicate_observations_thresholds_and_utf16_order() {
        let mut pages = Vec::new();
        let mut labels = vec!["/𐀀".to_owned(), "/".to_owned()];
        labels.extend((0..40).rev().map(|n| format!("/p{n:02}")));
        for label in &labels {
            pages.push(ShingledPage {
                url: label.clone(),
                shingles: (0..64).collect(),
            });
        }
        for label in ["/p00", "/p32", "/secondary"] {
            pages.push(ShingledPage {
                url: label.to_owned(),
                shingles: (1..=64).collect(),
            });
        }
        pages.push(pages[4].clone());
        labels.push("/secondary".into());
        labels.push("/unknown".into());
        for threshold in [0.6, 63. / 65., 1.] {
            for cap in [0, 5] {
                let expected = find_near_duplicates(pages.clone(), threshold, cap);
                let actual = RuleAnalysis::build(pages.clone(), threshold, cap);
                match expected {
                    Analysis::Compared { similar, .. } => {
                        assert!(similar
                            .values()
                            .any(|matches| matches.len() > REPORTED_URLS));
                        for label in &labels {
                            let expected: Vec<_> = similar
                                .get(label)
                                .into_iter()
                                .flatten()
                                .filter(|item| item.similarity > threshold)
                                .cloned()
                                .collect();
                            let found = actual.for_url(label).unwrap();
                            assert_eq!(found.count, expected.len(), "{label}");
                            assert_eq!(found.first, expected[..expected.len().min(REPORTED_URLS)]);
                        }
                    }
                    Analysis::TooManyCandidates { candidate_pairs } => {
                        assert_eq!(actual.for_url("/p00").err(), Some(candidate_pairs));
                    }
                }
            }
        }
    }

    #[test]
    fn dense_cohort_keeps_exact_counts_without_materializing_peer_pairs() {
        const PAGES: usize = 10_000;
        let pages = (0..PAGES)
            .map(|index| ShingledPage {
                url: format!("/p{index:05}"),
                shingles: (0..64).collect(),
            })
            .collect();
        // Equal shingles were collapsed before candidate budgeting.
        let analysis = RuleAnalysis::build(pages, 0.6, 0);
        for index in 0..PAGES {
            let own = format!("/p{index:05}");
            let matches = analysis.for_url(&own).unwrap();
            assert_eq!(matches.count, PAGES - 1);
            assert_eq!(matches.first.len(), REPORTED_URLS);
            assert!(!matches.first.iter().any(|m| m.url == own));
            let expected: Vec<_> = (0..=REPORTED_URLS)
                .filter(|&peer| peer != index)
                .take(REPORTED_URLS)
                .map(|peer| format!("/p{peer:05}"))
                .collect();
            assert_eq!(
                matches.first.iter().map(|m| &m.url).collect::<Vec<_>>(),
                expected.iter().collect::<Vec<_>>()
            );
        }
    }
}
