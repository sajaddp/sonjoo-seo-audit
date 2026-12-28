use super::{ShingledPage, SimilarPage, jaccard_sorted, minhash_signature};
use crate::rules::graph_store::GraphStore;
use anyhow::{Context as _, Result};
use rusqlite::{Connection, OptionalExtension, params};

const REPORTED_URLS: usize = 20;

pub(crate) struct RuleAnalysis {
    db: Result<GraphStore, &'static str>,
    candidates: usize,
    threshold: f64,
}

#[derive(Default)]
pub(crate) struct RuleMatches {
    pub(crate) candidates: usize,
    pub(crate) count: usize,
    pub(crate) first: Vec<SimilarPage>,
}

fn compare(a: &SimilarPage, b: &SimilarPage) -> std::cmp::Ordering {
    b.similarity
        .total_cmp(&a.similarity)
        .then_with(|| a.url.encode_utf16().cmp(b.url.encode_utf16()))
}
impl RuleMatches {
    fn merge(
        &mut self,
        count: usize,
        occurrences: usize,
        first: impl IntoIterator<Item = SimilarPage>,
    ) -> Result<()> {
        self.count = count
            .checked_mul(occurrences)
            .and_then(|n| self.count.checked_add(n))
            .context("Duplicate occurrence count overflow")?;
        for candidate in first {
            for _ in 0..occurrences.min(REPORTED_URLS) {
                let pos = self
                    .first
                    .partition_point(|p| !compare(p, &candidate).is_gt());
                if pos >= REPORTED_URLS {
                    break;
                }
                if self.first.len() == REPORTED_URLS {
                    self.first.pop();
                }
                self.first.insert(pos, candidate.clone());
            }
        }
        Ok(())
    }
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|n| n.to_le_bytes()).collect()
}
fn decode(data: &[u8]) -> Result<Vec<u32>> {
    anyhow::ensure!(data.len().is_multiple_of(4), "Incomplete shingle record");
    Ok(data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect())
}

// Insert an entire cohort only once. The BLOB key compares all shingles, even on hash collisions.
fn index(
    db: &Connection,
    pages: impl IntoIterator<Item = ShingledPage>,
    cap: usize,
    count: &mut usize,
    retention: Option<(f64, usize)>,
    cancelled: impl Fn() -> bool,
) -> Result<Option<&'static str>> {
    db.execute_batch("CREATE TABLE cohorts(id INTEGER PRIMARY KEY,shingles BLOB UNIQUE,signature BLOB,n INTEGER DEFAULT 0);
        CREATE TABLE members(cohort INTEGER,url TEXT,sort BLOB);
        CREATE INDEX by_cohort ON members(cohort,sort);
        CREATE INDEX by_url ON members(url,cohort);
        CREATE TABLE buckets(band INTEGER,key BLOB,id INTEGER,PRIMARY KEY(band,key,id)) WITHOUT ROWID;
        CREATE TABLE confirmed(a INTEGER,b INTEGER,score REAL,PRIMARY KEY(a,b)) WITHOUT ROWID;
        CREATE TABLE summaries(id INTEGER PRIMARY KEY,n INTEGER,data TEXT);")?;
    let mut existing = db.prepare("SELECT id FROM cohorts WHERE shingles=?1")?;
    let mut insert =
        db.prepare("INSERT INTO cohorts(shingles,signature) VALUES(?1,?2) RETURNING id")?;
    let mut bucket = db.prepare("SELECT id FROM buckets WHERE band=?1 AND key=?2 ORDER BY id")?;
    let mut register = db.prepare("INSERT INTO buckets VALUES(?1,?2,?3)")?;
    let mut get = db.prepare("SELECT signature FROM cohorts WHERE id=?1")?;
    let mut fetch = db.prepare("SELECT shingles FROM cohorts WHERE id=?1")?;
    let mut accept = db.prepare("INSERT INTO confirmed VALUES(?1,?2,?3),(?2,?1,?3)")?;
    // One stamp per earlier cohort, reused across all 32 bands and subsequent pages.
    let mut seen = vec![0usize];
    let mut stored = 0;
    let mut hits = 0usize;
    let mut member = db.prepare("INSERT INTO members VALUES(?1,?2,?3)")?;
    for ShingledPage { url, shingles } in pages {
        anyhow::ensure!(!cancelled(), "Near-duplicate comparison cancelled");
        if shingles.is_empty() {
            continue;
        }
        let key = bytes(&shingles);
        let id = if let Some(id) = existing
            .query_row([&key], |r| r.get::<_, usize>(0))
            .optional()?
        {
            id
        } else {
            let signature = bytes(&minhash_signature(&shingles));
            let id: usize = insert.query_row(params![key, signature], |r| r.get(0))?;
            seen.push(0);
            for (band, part) in signature.as_chunks::<16>().0.iter().enumerate() {
                let mut others = bucket.query(params![band, part])?;
                while let Some(row) = others.next()? {
                    hits = hits.wrapping_add(1);
                    if hits.is_multiple_of(1024) {
                        anyhow::ensure!(!cancelled(), "Near-duplicate comparison cancelled");
                    }
                    let other: usize = row.get(0)?;
                    if seen[other] == id {
                        continue;
                    }
                    seen[other] = id;
                    *count = count.checked_add(1).context("Candidate count overflow")?;
                    if *count > cap {
                        return Ok(Some("comparison"));
                    }
                    let mut signatures = get.query([other])?;
                    let record = signatures.next()?.context("Missing cohort")?;
                    let previous = record.get_ref(0)?.as_blob()?;
                    anyhow::ensure!(previous.len() == 512, "Invalid MinHash signature");
                    let same = previous
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(signature.as_chunks::<4>().0.iter())
                        .filter(|(a, b)| a == b)
                        .count();
                    if (same as f64) / 128. < 0.4 {
                        continue;
                    }
                    let previous = fetch.query_row([other], |r| r.get::<_, Vec<u8>>(0))?;
                    let score = jaccard_sorted(&decode(&previous)?, &shingles);
                    if let Some((minimum, limit)) = retention {
                        if score <= minimum {
                            continue;
                        }
                        if stored == limit {
                            return Ok(Some("match storage"));
                        }
                    }
                    accept.execute(params![other, id, score])?;
                    stored += 1;
                }
                register.execute(params![band, part, id])?;
            }
            id
        };
        let sort: Vec<_> = url.encode_utf16().flat_map(u16::to_be_bytes).collect();
        member.execute(params![id, url, sort])?;
    }
    anyhow::ensure!(!cancelled(), "Near-duplicate comparison cancelled");
    db.execute_batch(
        "UPDATE cohorts SET n=(SELECT count(*) FROM members WHERE cohort=cohorts.id)",
    )?;
    Ok(None)
}

fn sample(db: &Connection, id: i64, exclude: Option<&str>, score: f64) -> Result<Vec<SimilarPage>> {
    let mut stmt =
        db.prepare_cached("SELECT url FROM members WHERE cohort=?1 ORDER BY sort LIMIT ?2")?;
    let mut rows = stmt.query(params![id, REPORTED_URLS + 1])?;
    let mut first = Vec::new();
    let mut skip = exclude;
    while let Some(row) = rows.next()? {
        let url = row.get_ref(0)?.as_str()?;
        if Some(url) == skip {
            skip = None;
            continue;
        }
        first.push(SimilarPage {
            url: url.into(),
            similarity: score,
        });
        if first.len() == REPORTED_URLS {
            break;
        }
    }
    Ok(first)
}

impl RuleAnalysis {
    pub(crate) fn build(
        pages: impl IntoIterator<Item = ShingledPage>,
        threshold: f64,
        cap: usize,
        storage_limit: usize,
        cancelled: impl Fn() -> bool,
    ) -> Self {
        let mut candidates = 0;
        let mut exhausted = None;
        let db = GraphStore::build(|db| {
            exhausted = index(
                db,
                pages,
                cap,
                &mut candidates,
                Some((threshold, storage_limit)),
                cancelled,
            )?;
            Ok(())
        });
        Self {
            db: exhausted.map_or(Ok(db), Err),
            candidates,
            threshold,
        }
    }
    pub(crate) fn check(&self) -> Result<()> {
        self.db.as_ref().map_or(Ok(()), GraphStore::check)
    }
    pub(crate) fn for_url(
        &self,
        url: &str,
        cancelled: impl Fn() -> bool,
    ) -> Result<RuleMatches, (usize, &'static str)> {
        let store = self
            .db
            .as_ref()
            .map_err(|reason| (self.candidates, *reason))?;
        let matches = store.read(|db|{
            let mut matches=RuleMatches{candidates:self.candidates,..Default::default()};
            let mut memberships=db.prepare_cached("SELECT cohort,n,count(*) FROM members JOIN cohorts ON cohort=id WHERE url=?1 GROUP BY cohort")?;
            let mut rows=memberships.query([url])?;
            while let Some(row)=rows.next()?{
                let id:i64=row.get(0)?;
                let n:usize=row.get(1)?;
                let repeats:usize=row.get(2)?;
                if self.threshold<1. && n>1{
                    matches.merge(n-1,repeats,sample(db,id,Some(url),1.)?)?;
                }
                let saved=db.prepare_cached("SELECT n,data FROM summaries WHERE id=?1")?.query_row([id],|r|Ok((r.get::<_,usize>(0)?,r.get::<_,String>(1)?))).optional()?;
                let summary=if let Some((count,data))=saved{
                    let first:Vec<(String,u64)>=serde_json::from_str(&data)?;
                    RuleMatches{candidates:self.candidates,count,first:first.into_iter().map(|(url,bits)|SimilarPage{url,similarity:f64::from_bits(bits)}).collect()}
                }else{
                    let mut result=RuleMatches::default();
                    let mut stmt=db.prepare_cached("SELECT b,n,score FROM confirmed JOIN cohorts ON id=b WHERE a=?1 AND score>?2")?;
                    let mut pairs=stmt.query(params![id,self.threshold])?;
                    while let Some(pair)=pairs.next()?{
                        anyhow::ensure!(!cancelled(), "Near-duplicate comparison cancelled");
                        result.merge(pair.get(1)?,1,sample(db,pair.get(0)?,None,pair.get(2)?)?)?;
                    }
                    let first=result.first.iter().map(|p|(&p.url,p.similarity.to_bits())).collect::<Vec<_>>();
                    db.prepare_cached("INSERT INTO summaries VALUES(?1,?2,?3)")?.execute(params![id,result.count,serde_json::to_string(&first)?])?;
                    result
                };
                matches.merge(summary.count,repeats,summary.first)?;
            }
            Ok(matches)
        });
        store
            .check()
            .map_err(|_| (self.candidates, "interrupted"))?;
        Ok(matches)
    }
}

// The public owned result includes equality and all pairs. Only expand it when requested.
pub(super) fn all(pages: Vec<ShingledPage>, threshold: f64, cap: usize) -> Result<super::Analysis> {
    let db = crate::resource::scratch()?;
    let mut candidate_pairs = 0;
    if index(&db, pages, cap, &mut candidate_pairs, None, || false)?.is_some() {
        return Ok(super::Analysis::TooManyCandidates { candidate_pairs });
    }
    let mut similar = std::collections::BTreeMap::<String, Vec<SimilarPage>>::new();
    let mut pairs=db.prepare("SELECT l.url,r.url,1.0 FROM members l JOIN members r ON l.cohort=r.cohort WHERE l.rowid!=r.rowid
        UNION ALL SELECT l.url,r.url,c.score FROM confirmed c JOIN members l ON l.cohort=c.a JOIN members r ON r.cohort=c.b WHERE c.score>=?1 OR ?1 IS NULL")?;
    let mut rows = pairs.query([threshold])?;
    while let Some(row) = rows.next()? {
        similar.entry(row.get(0)?).or_default().push(SimilarPage {
            url: row.get(1)?,
            similarity: row.get(2)?,
        });
    }
    for values in similar.values_mut() {
        values.sort_by(compare);
    }
    Ok(super::Analysis::Compared {
        similar,
        candidate_pairs,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::group2::near_duplicates::{Analysis, find_near_duplicates};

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
                let actual = RuleAnalysis::build(pages.clone(), threshold, cap, 100, || false);
                match expected {
                    Analysis::Compared { similar, .. } => {
                        assert!(
                            similar
                                .values()
                                .any(|matches| matches.len() > REPORTED_URLS)
                        );
                        for label in &labels {
                            let expected: Vec<_> = similar
                                .get(label)
                                .into_iter()
                                .flatten()
                                .filter(|item| item.similarity > threshold)
                                .cloned()
                                .collect();
                            let found = actual.for_url(label, || false).unwrap();
                            assert_eq!(found.count, expected.len(), "{label}");
                            assert_eq!(found.first, expected[..expected.len().min(REPORTED_URLS)]);
                        }
                    }
                    Analysis::TooManyCandidates { candidate_pairs } => {
                        assert_eq!(
                            actual.for_url("/p00", || false).err(),
                            Some((candidate_pairs, "comparison"))
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn repeated_bands_count_once_across_directories_and_stop_on_budget_or_cancellation() {
        let pages = [("/sale/a", 0), ("/catalog/b", 1), ("/archive/c", 2)].map(|(url, start)| {
            ShingledPage {
                url: url.into(),
                shingles: (start..start + 200).collect(),
            }
        });
        let result = RuleAnalysis::build(pages.clone(), 0.8, 3, 100, || false);
        result.check().unwrap();
        let found = result.for_url("/sale/a", || false).unwrap();
        assert_eq!(found.candidates, 3);
        assert_eq!(found.count, 2);
        assert_eq!(found.first[0].url, "/catalog/b");
        assert_eq!(found.first[0].similarity, 199. / 201.);
        let partial = RuleAnalysis::build(pages.clone(), 0.8, 2, 100, || false);
        partial.check().unwrap();
        assert_eq!(
            partial.for_url("/sale/a", || false).err(),
            Some((3, "comparison"))
        );
        let limited = RuleAnalysis::build(pages.clone(), 0.8, 3, 1, || false);
        assert_eq!(
            limited.for_url("/sale/a", || false).err(),
            Some((2, "match storage"))
        );
        let remaining = std::cell::Cell::new(1usize);
        let stopped = RuleAnalysis::build(pages.clone(), 0.8, 3, 100, || remaining.replace(0) == 0);
        assert!(stopped.check().is_err());
        assert!(stopped.for_url("/sale/a", || false).is_err());
        let retry = RuleAnalysis::build(pages.into_iter().rev(), 0.8, 3, 100, || false);
        assert_eq!(
            retry.for_url("/sale/a", || false).unwrap().first,
            found.first
        );
    }

    #[test]
    fn cancellation_is_polled_inside_dense_buckets() {
        let pages_seen = std::cell::Cell::new(0);
        let polls = std::cell::Cell::new(0);
        let pages = (0..32).map(|start| {
            pages_seen.set(pages_seen.get() + 1);
            ShingledPage {
                url: format!("/{start}"),
                shingles: (start..start + 200).collect(),
            }
        });
        let result = RuleAnalysis::build(pages, 0.8, 1000, 1000, || {
            polls.set(polls.get() + 1);
            polls.get() > pages_seen.get()
        });
        assert!(result.check().is_err());
        assert!(pages_seen.get() < 32);
    }

    #[test]
    fn dense_cohort_keeps_exact_counts_without_materializing_peer_pairs() {
        const PAGES: usize = 10_000;
        let pages = (0..PAGES)
            .map(|index| ShingledPage {
                url: format!("/p{index:05}"),
                shingles: (0..64).collect(),
            })
            .collect::<Vec<_>>();
        // Equal shingles were collapsed before candidate budgeting.
        let analysis = RuleAnalysis::build(pages, 0.6, 0, 100, || false);
        for index in 0..PAGES {
            let own = format!("/p{index:05}");
            let matches = analysis.for_url(&own, || false).unwrap();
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
