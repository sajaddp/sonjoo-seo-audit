//! String ordering used by the pinned source's external-link priorities and reports.
//! Node's measured default is en-US, variant sensitivity, punctuation retained,
//! numeric ordering disabled, and caseFirst=false. URLSearchParams sorting is separate.
use icu_collator::{
    options::{AlternateHandling, CaseLevel, CollatorOptions, Strength},
    preferences::{CollationCaseFirst, CollationNumericOrdering},
    CollatorBorrowed, CollatorPreferences,
};
use icu_locale::locale;
use std::{cmp::Ordering, sync::LazyLock};

static COLLATOR: LazyLock<CollatorBorrowed<'static>> = LazyLock::new(|| {
    let mut preferences: CollatorPreferences = locale!("en-US").into();
    preferences.case_first = Some(CollationCaseFirst::False);
    preferences.numeric_ordering = Some(CollationNumericOrdering::False);
    let mut options = CollatorOptions::default();
    options.strength = Some(Strength::Tertiary);
    options.alternate_handling = Some(AlternateHandling::NonIgnorable);
    options.case_level = Some(CaseLevel::Off);
    CollatorBorrowed::try_new(preferences, options).expect("compiled en-US collation data")
});

/// Match the reference runtime's `a.localeCompare(b)` ordering without changing strings.
pub fn compare(a: &str, b: &str) -> Ordering {
    COLLATOR.compare(a, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn every_pair_and_stable_sort_match_executed_source_locale_compare() {
        let corpus: Value =
            serde_json::from_str(include_str!("../tests/fixtures/collation-reference.json"))
                .unwrap();
        assert_eq!(corpus["resolved"]["locale"], "en-US");
        let strings: Vec<_> = corpus["strings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect();
        let expected = corpus["comparisons"].as_array().unwrap();
        assert_eq!(expected.len(), strings.len() * strings.len());
        for (left_index, left) in strings.iter().enumerate() {
            for (right_index, right) in strings.iter().enumerate() {
                let expected = match expected[left_index * strings.len() + right_index]
                    .as_i64()
                    .unwrap()
                {
                    -1 => Ordering::Less,
                    0 => Ordering::Equal,
                    1 => Ordering::Greater,
                    value => panic!("Unexpected comparison sign {value}"),
                };
                assert_eq!(compare(left, right), expected, "{left:?} vs {right:?}");
            }
        }
        let mut sorted = strings;
        sorted.sort_by(|left, right| compare(left, right));
        assert_eq!(serde_json::json!(sorted), corpus["sorted"]);
    }
}
