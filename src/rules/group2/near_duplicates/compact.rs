use super::{jaccard_sorted, minhash_signature, ShingledPage, SimilarPage};
use crate::rules::graph_store::GraphStore;
use anyhow::{Context as _, Result};
use rusqlite::{params, Connection, OptionalExtension};

const REPORTED_URLS: usize = 20;

pub(crate) struct RuleAnalysis {
    db: GraphStore,
    candidates: usize,
    cap: usize,
    threshold: f64,
}

#[derive(Default)]
pub(crate) struct RuleMatches {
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
) -> Result<()> {
    db.execute_batch("CREATE TABLE cohorts(id INTEGER PRIMARY KEY,shingles BLOB UNIQUE,signature BLOB,n INTEGER DEFAULT 0);
        CREATE TABLE members(cohort INTEGER,url TEXT,sort BLOB);
        CREATE INDEX by_cohort ON members(cohort,sort);
        CREATE INDEX by_url ON members(url,cohort);
        CREATE TABLE buckets(band INTEGER,key BLOB,id INTEGER,PRIMARY KEY(band,key,id)) WITHOUT ROWID;
        CREATE TABLE candidates(a INTEGER,b INTEGER,PRIMARY KEY(a,b)) WITHOUT ROWID;
        CREATE TABLE confirmed(a INTEGER,b INTEGER,score REAL,PRIMARY KEY(a,b)) WITHOUT ROWID;
        CREATE TABLE summaries(id INTEGER PRIMARY KEY,n INTEGER,data TEXT);")?;
    let mut existing = db.prepare("SELECT id FROM cohorts WHERE shingles=?1")?;
    let mut insert =
        db.prepare("INSERT INTO cohorts(shingles,signature) VALUES(?1,?2) RETURNING id")?;
    let mut bucket = db.prepare("SELECT id FROM buckets WHERE band=?1 AND key=?2")?;
    let mut register = db.prepare("INSERT INTO buckets VALUES(?1,?2,?3)")?;
    let mut candidate = db.prepare("INSERT OR IGNORE INTO candidates VALUES(?1,?2)")?;
    let mut member = db.prepare("INSERT INTO members VALUES(?1,?2,?3)")?;
    for ShingledPage { url, shingles } in pages {
        if shingles.is_empty() {
            continue;
        }
        let key = bytes(&shingles);
        let id = if let Some(id) = existing
            .query_row([&key], |r| r.get::<_, i64>(0))
            .optional()?
        {
            id
        } else {
            let signature = bytes(&minhash_signature(&shingles));
            let id: i64 = insert.query_row(params![key, signature], |r| r.get(0))?;
            for (band, part) in signature.as_chunks::<16>().0.iter().enumerate() {
                let mut others = bucket.query(params![band, part])?;
                while let Some(row) = others.next()? {
                    *count = count
                        .checked_add(candidate.execute(params![row.get::<_, i64>(0)?, id])?)
                        .context("Candidate count overflow")?;
                    if *count > cap {
                        return Ok(());
                    }
                }
                register.execute(params![band, part, id])?;
            }
            id
        };
        let sort: Vec<_> = url.encode_utf16().flat_map(u16::to_be_bytes).collect();
        member.execute(params![id, url, sort])?;
    }
    db.execute_batch(
        "UPDATE cohorts SET n=(SELECT count(*) FROM members WHERE cohort=cohorts.id)",
    )?;
    let mut pairs=db.prepare("SELECT a,b,l.signature,r.signature FROM candidates JOIN cohorts l ON a=l.id JOIN cohorts r ON b=r.id")?;
    let mut rows = pairs.query([])?;
    let mut get = db.prepare("SELECT shingles FROM cohorts WHERE id=?1")?;
    let mut accept = db.prepare("INSERT INTO confirmed VALUES(?1,?2,?3),(?2,?1,?3)")?;
    while let Some(row) = rows.next()? {
        let left = row.get_ref(2)?.as_blob()?;
        let right = row.get_ref(3)?.as_blob()?;
        anyhow::ensure!(
            left.len() == 512 && right.len() == 512,
            "Invalid MinHash signature"
        );
        let same = left
            .as_chunks::<4>()
            .0
            .iter()
            .zip(right.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a == b)
            .count();
        if (same as f64) / 128. < 0.4 {
            continue;
        }
        let a: i64 = row.get(0)?;
        let b: i64 = row.get(1)?;
        let mut fetch = |id: i64| decode(&get.query_row([id], |r| r.get::<_, Vec<u8>>(0))?);
        let score = jaccard_sorted(&fetch(a)?, &fetch(b)?);
        accept.execute(params![a, b, score])?;
    }
    Ok(())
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
    ) -> Self {
        let mut candidates = 0;
        let db = GraphStore::build(|db| index(db, pages, cap, &mut candidates));
        Self {
            db,
            candidates,
            threshold,
            cap,
        }
    }
    pub(crate) fn check(&self) -> Result<()> {
        self.db.check()
    }
    pub(crate) fn for_url(&self, url: &str) -> Result<RuleMatches, usize> {
        if self.candidates > self.cap {
            return Err(self.candidates);
        }
        Ok(self.db.read(|db|{
            let mut matches=RuleMatches::default();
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
                    RuleMatches{count,first:first.into_iter().map(|(url,bits)|SimilarPage{url,similarity:f64::from_bits(bits)}).collect()}
                }else{
                    let mut result=RuleMatches::default();
                    let mut stmt=db.prepare_cached("SELECT b,n,score FROM confirmed JOIN cohorts ON id=b WHERE a=?1 AND score>?2")?;
                    let mut pairs=stmt.query(params![id,self.threshold])?;
                    while let Some(pair)=pairs.next()?{
                        result.merge(pair.get(1)?,1,sample(db,pair.get(0)?,None,pair.get(2)?)?)?;
                    }
                    let first=result.first.iter().map(|p|(&p.url,p.similarity.to_bits())).collect::<Vec<_>>();
                    db.prepare_cached("INSERT INTO summaries VALUES(?1,?2,?3)")?.execute(params![id,result.count,serde_json::to_string(&first)?])?;
                    result
                };
                matches.merge(summary.count,repeats,summary.first)?;
            }
            Ok(matches)
        }))
    }
}

// The public owned result includes equality and all pairs. Only expand it when requested.
pub(super) fn all(pages: Vec<ShingledPage>, threshold: f64, cap: usize) -> Result<super::Analysis> {
    let db = Connection::open("")?;
    db.execute_batch(
        "PRAGMA temp_store=FILE; PRAGMA cache_size=-2048; PRAGMA mmap_size=0; BEGIN;",
    )?;
    let mut candidate_pairs = 0;
    index(&db, pages, cap, &mut candidate_pairs)?;
    if candidate_pairs > cap {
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
            .collect::<Vec<_>>();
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
