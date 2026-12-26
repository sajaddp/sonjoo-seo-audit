//! Internal link scoring and site graph construction.
//! This is an informational PageRank metric; it never changes audit scoring.
use crate::{
    context::Context,
    engine::{google_directives, robots_allowed},
};
use anyhow::{Context as _, Result};
use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::ser::{Error as _, SerializeMap};
#[cfg(test)]
use serde_json::Map;
use serde_json::{Value, json};
#[cfg(test)]
use std::sync::Arc;
use std::{cmp::Ordering, sync::Mutex};
use url::Url;

mod graph;
#[cfg(test)]
use graph::weighted_scores;
const SUMMARY_SIZE: usize = 10;

fn normalize_url(raw: &str) -> String {
    crate::url_filter::UrlFilter::normalize_with_options(raw, &Default::default())
}

/// Every graph URL uses the same configured normalizer as crawl discovery.
fn normalize_for(contexts: &[Context], raw: &str) -> String {
    contexts.first().map_or_else(
        || normalize_url(raw),
        |context| context.normalize_site_url(raw),
    )
}

pub(crate) fn canonical(context: &Context) -> Option<String> {
    let base = context.document_url();
    if let Some(raw) = context.attr("link[rel=canonical]", "href") {
        return base.join(&raw).ok().map(|url| url.to_string());
    }
    let header = context.header("link")?;
    let segments = Regex::new(r",\s*<").expect("constant regex");
    let target_pattern = Regex::new(r"^\s*<([^>]*)>\s*(.*)$").expect("constant regex");
    let rel_pattern =
        Regex::new(r#"(?i)(?:^|;)\s*rel\s*=\s*"?([^";]+)"?"#).expect("constant regex");
    for segment in segments.split(header) {
        let segment = if segment.trim_start().starts_with('<') {
            segment.to_owned()
        } else {
            format!("<{segment}")
        };
        let Some(target) = target_pattern.captures(&segment) else {
            continue;
        };
        let Some(rel) = rel_pattern.captures(&target[2]) else {
            continue;
        };
        if rel[1]
            .to_lowercase()
            .split_whitespace()
            .any(|value| value == "canonical")
        {
            return base.join(&target[1]).ok().map(|url| url.to_string());
        }
    }
    None
}

pub(crate) struct LinkIndex {
    db: Connection,
    pagination: Regex,
    hostname: Option<String>,
}

impl LinkIndex {
    pub(crate) fn new() -> Result<Self> {
        let db = crate::resource::temporary_database()?;
        db.execute_batch("CREATE TABLE pages(id INTEGER PRIMARY KEY, url TEXT UNIQUE, ordinal INTEGER, status INTEGER,
            redirect TEXT, canonical TEXT, limited INTEGER, eligible INTEGER);
        CREATE TABLE nodes(id INTEGER PRIMARY KEY,url TEXT UNIQUE,canonical INTEGER, eligible INTEGER DEFAULT 0, score REAL);
        CREATE TABLE links(ordinal INTEGER, target TEXT, nofollow INTEGER);
        CREATE INDEX by_source ON links(ordinal);
        CREATE TABLE sources(node INTEGER, ordinal INTEGER);
        CREATE INDEX by_node ON sources(node); BEGIN;")?;
        let pagination =
            Regex::new(r"(?i)[?&](page|p|pg|paged)=\d+|/page/\d+/?$").expect("constant regex");
        Ok(Self {
            db,
            pagination,
            hostname: None,
        })
    }

    pub(crate) fn record(
        &mut self,
        ordinal: usize,
        context: &Context,
        normalize: &impl Fn(&str) -> String,
    ) -> Result<()> {
        // On duplicate normalized URLs the last observation replaces the first,
        // retaining the first insertion position.
        let mut insert = self.db.prepare_cached(
            "INSERT INTO pages(url,ordinal,status,redirect,canonical,limited,eligible)
        VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(url) DO UPDATE SET ordinal=?2,status=?3,
        redirect=?4,canonical=?5,limited=?6,eligible=?7",
        )?;
        // Contexts fetched through a redirect can retain the final URL; the
        // first recorded hop is the crawl's requested URL, as upstream records it.
        let requested = if context.redirect_chain.len() > 1 {
            context
                .redirect_chain
                .first()
                .and_then(|hop| hop["url"].as_str())
                .unwrap_or(context.url.as_str())
        } else {
            context.url.as_str()
        };
        let key = normalize(requested);
        let indexed;
        let recorded = if let Some(peers) = &context.peers {
            indexed = peers.lookup(crate::peers::Identity::Normalized, &key)?;
            indexed.as_ref()
        } else {
            context.site_pages.iter().find(|page| {
                page["url"]
                    .as_str()
                    .is_some_and(|url| normalize(url) == key)
            })
        };
        let rate_limited = recorded.is_some_and(|page| page["rateLimited"] == true);
        let canonical = canonical(context).as_deref().map(normalize);
        let directives = google_directives(context);
        let noindex = directives
            .iter()
            .any(|value| value == "noindex" || value == "none")
            || recorded.is_some_and(|page| page["noindex"] == true);
        let blocked = recorded.is_some_and(|page| page["disallowed"] == true)
            || Url::parse(requested).is_ok_and(|url| {
                !robots_allowed(
                    context.robots_txt.as_deref().unwrap_or(""),
                    &url,
                    crate::AUDIT_USER_AGENT,
                )
            });
        let eligible = !rate_limited
            && (200..300).contains(&context.status)
            && !noindex
            && !blocked
            && canonical.as_ref().is_none_or(|url| url == &key)
            && !self.pagination.is_match(requested)
            && !context.has("link[rel=prev]")
            && !recorded.is_some_and(|page| page["isPaginated"] == true);
        let redirect = if context.redirect_chain.len() > 1 {
            context
                .redirect_chain
                .last()
                .and_then(|hop| hop["url"].as_str())
                .map(normalize)
        } else {
            None
        };
        insert.execute(params![
            key,
            ordinal,
            context.status,
            redirect,
            canonical,
            rate_limited,
            eligible
        ])?;
        if ordinal == 0 {
            self.hostname = context.url.host_str().map(str::to_owned);
        }
        // Keep only the edges needed after redirect resolution. Repeated links
        // and nofollow links both contribute to the original outdegree.
        if context.status != 0 && !rate_limited {
            let mut edge = self
                .db
                .prepare_cached("INSERT INTO links VALUES(?1,?2,?3)")?;
            for link in context.links.iter().filter(|link| link.is_internal) {
                let target = normalize(&link.href);
                if target != key
                    && Url::parse(&target)
                        .is_ok_and(|url| url.host_str() == self.hostname.as_deref())
                {
                    edge.execute(params![ordinal, target, link.is_no_follow])?;
                }
            }
        }
        Ok(())
    }
}

fn index_pages(contexts: &[Context]) -> Result<LinkIndex> {
    let mut index = LinkIndex::new()?;
    for (ordinal, context) in contexts.iter().enumerate() {
        index.record(ordinal, context, &|url| normalize_for(contexts, url))?;
    }
    Ok(index)
}

#[cfg(test)]
fn pages_from_contexts(contexts: &[Context]) -> Vec<TestPage<'_>> {
    let db = index_pages(contexts).unwrap().db;
    let mut stmt = db
        .prepare("SELECT url,ordinal,limited,eligible FROM pages ORDER BY id")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok(TestPage {
                key: r.get(0)?,
                context: &contexts[r.get::<_, usize>(1)?],
                rate_limited: r.get(2)?,
                eligible: r.get(3)?,
            })
        })
        .unwrap();
    rows.collect::<rusqlite::Result<_>>().unwrap()
}

#[cfg(test)]
struct TestPage<'a> {
    key: String,
    context: &'a Context,
    rate_limited: bool,
    eligible: bool,
}

// URL serializations are ASCII. Match the reference's en-US localeCompare
// punctuation ordering and deferred case ordering without a UI/runtime dependency.
fn compare_urls(left: &str, right: &str) -> Ordering {
    const PUNCTUATION: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    let primary = |ch: u8| -> u16 {
        if let Some(rank) = PUNCTUATION.bytes().position(|candidate| candidate == ch) {
            rank as u16
        } else if ch.is_ascii_digit() {
            100 + (ch - b'0') as u16
        } else if ch.is_ascii_alphabetic() {
            200 + (ch.to_ascii_lowercase() - b'a') as u16
        } else {
            300 + ch as u16
        }
    };
    let order = left.bytes().map(primary).cmp(right.bytes().map(primary));
    if order != Ordering::Equal {
        return order;
    }
    left.bytes()
        .map(|ch| u8::from(ch.is_ascii_uppercase()))
        .cmp(right.bytes().map(|ch| u8::from(ch.is_ascii_uppercase())))
}
fn score_json(score: f64) -> Value {
    if score.fract() == 0.0 {
        json!(score as i64)
    } else {
        json!(score)
    }
}

/// Stream scores in node order, propagating temporary storage and writer errors.
pub fn write_link_score_summary(contexts: &[Context], output: impl std::io::Write) -> Result<()> {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Report<'a> {
        link_scores: &'a LinkScores,
        link_score_summary: &'a Value,
    }
    let scores = link_scores(index_pages(contexts)?)?;
    serde_json::to_writer(
        output,
        &Report {
            link_scores: &scores,
            link_score_summary: &scores.summary,
        },
    )?;
    Ok(())
}

/// Convenience for callers explicitly requesting an owned JSON value.
pub fn link_score_summary(contexts: &[Context]) -> Value {
    index_pages(contexts)
        .and_then(link_scores)
        .and_then(|scores| scores.value())
        .expect("computing link score summary")
}

// Match the ten-hop reference limit, including cyclic redirect aliases.
fn resolve(db: &Connection, url: &str) -> Result<String> {
    let mut key = url.to_owned();
    let mut statement =
        db.prepare_cached("SELECT redirect FROM pages WHERE url=?1 AND redirect IS NOT NULL")?;
    for _ in 0..10 {
        let Some(next) = statement
            .query_row([&key], |r| r.get::<_, String>(0))
            .optional()?
        else {
            break;
        };
        if key == next {
            break;
        }
        key = next;
    }
    Ok(key)
}
fn node(db: &Connection, url: &str) -> Result<Option<usize>> {
    let key = resolve(db, url)?;
    Ok(db
        .prepare_cached("SELECT id FROM nodes WHERE url=?1")?
        .query_row([key], |r| r.get(0))
        .optional()?)
}

pub(crate) fn link_scores(index: LinkIndex) -> Result<LinkScores> {
    let db = index.db;
    let mut n = 0usize;
    {
        let mut scan =
            db.prepare("SELECT url FROM pages WHERE status=200 AND NOT limited ORDER BY id")?;
        let mut rows = scan.query([])?;
        let mut insert = db.prepare("INSERT OR IGNORE INTO nodes(id,url) VALUES(?1,?2)")?;
        while let Some(r) = rows.next()? {
            let url = resolve(&db, r.get_ref(0)?.as_str()?)?;
            n = n
                .checked_add(insert.execute(params![n, url])?)
                .context("Link node count overflow")?;
        }
    }
    {
        let mut scan = db.prepare(
            "SELECT url,ordinal,status,limited,eligible,canonical FROM pages ORDER BY id",
        )?;
        let mut rows = scan.query([])?;
        while let Some(r) = rows.next()? {
            let key = r.get_ref(0)?.as_str()?;
            if r.get::<_, bool>(4)? {
                db.prepare_cached("UPDATE nodes SET eligible=1 WHERE url=?1")?
                    .execute([key])?;
            }
            let Some(from) = node(&db, key)? else {
                continue;
            };
            if let Some(canonical) = r.get::<_, Option<String>>(5)?
                && let Some(target) = node(&db, &canonical)?.filter(|&target| target != from)
            {
                db.prepare_cached("UPDATE nodes SET canonical=?2 WHERE id=?1")?
                    .execute(params![from, target])?;
            }
            if r.get::<_, u16>(2)? != 0 && !r.get::<_, bool>(3)? {
                db.prepare_cached("INSERT INTO sources VALUES(?1,?2)")?
                    .execute(params![from, r.get::<_, usize>(1)?])?;
            }
        }
    }
    let mut graph = graph::Builder::new(n)?;
    {
        let mut scan = db.prepare("SELECT id,canonical FROM nodes ORDER BY id")?;
        let mut rows = scan.query([])?;
        let mut links = db.prepare(
            "SELECT l.target,l.nofollow FROM sources s JOIN links l ON l.ordinal=s.ordinal
             WHERE s.node=?1 ORDER BY s.rowid,l.rowid",
        )?;
        while let Some(r) = rows.next()? {
            let from = r.get::<_, usize>(0)?;
            if let Some(target) = r.get::<_, Option<usize>>(1)? {
                graph.follow(target)?;
                graph.finish_row(1)?;
                continue;
            }
            let mut degree = 0usize;
            let mut edges = links.query([from])?;
            while let Some(edge) = edges.next()? {
                if let Some(target) = node(&db, edge.get_ref(0)?.as_str()?)?.filter(|&t| t != from)
                {
                    degree = degree.checked_add(1).context("Link degree overflow")?;
                    if !edge.get::<_, bool>(1)? {
                        graph.follow(target)?;
                    }
                }
            }
            graph.finish_row(degree)?;
        }
    }
    db.execute_batch("DROP TABLE links; DROP TABLE sources; DROP TABLE pages;")?;
    graph.scores(|id, score| {
        anyhow::ensure!(
            db.prepare_cached("UPDATE nodes SET score=?2 WHERE id=?1")?
                .execute(params![id, score])?
                == 1,
            "Unknown link score node"
        );
        Ok(())
    })?;
    LinkScores::finish(db, n)
}

struct Ranked {
    ordinal: usize,
    url: String,
    score: f64,
}
fn rank_order(left: &Ranked, right: &Ranked) -> Ordering {
    right
        .score
        .total_cmp(&left.score)
        .then_with(|| compare_urls(&left.url, &right.url))
        .then_with(|| left.ordinal.cmp(&right.ordinal))
}
fn retain_ranked(
    selected: &mut Vec<Ranked>,
    candidate: Ranked,
    order: impl Fn(&Ranked, &Ranked) -> Ordering,
) {
    let spot = selected.partition_point(|current| order(current, &candidate).is_lt());
    if spot < SUMMARY_SIZE {
        if selected.len() == SUMMARY_SIZE {
            selected.pop();
        }
        selected.insert(spot, candidate);
    }
}

pub(crate) struct LinkScores {
    db: Mutex<Connection>,
    pub(crate) summary: Value,
    pub(crate) len: usize,
}
impl LinkScores {
    fn finish(db: Connection, len: usize) -> Result<Self> {
        db.execute_batch("COMMIT")?;
        let mut top = Vec::with_capacity(SUMMARY_SIZE);
        let mut lowest = Vec::with_capacity(SUMMARY_SIZE);
        {
            let mut stmt = db.prepare("SELECT id,url,score,eligible FROM nodes ORDER BY id")?;
            for second in [false, true] {
                let mut rows = stmt.query([])?;
                while let Some(r) = rows.next()? {
                    let candidate = Ranked {
                        ordinal: r.get(0)?,
                        url: r.get(1)?,
                        score: r.get(2)?,
                    };
                    if !second {
                        retain_ranked(&mut top, candidate, rank_order);
                    } else if candidate.score < top[0].score
                        && r.get::<_, bool>(3)?
                        && !top.iter().any(|t| t.ordinal == candidate.ordinal)
                    {
                        retain_ranked(&mut lowest, candidate, |a, b| rank_order(b, a));
                    }
                }
            }
        }
        let entry = |item: Ranked| json!({"url":item.url,"score":score_json(item.score)});
        let summary = json!({"pages":len,"top":top.into_iter().map(entry).collect::<Vec<_>>(),"lowestIndexable":lowest.into_iter().map(entry).collect::<Vec<_>>()});
        Ok(Self {
            db: Mutex::new(db),
            summary,
            len,
        })
    }
    pub(crate) fn visit(&self, mut visit: impl FnMut(&str, f64) -> Result<()>) -> Result<()> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("Score index lock failed"))?;
        let mut query = db.prepare("SELECT url,score FROM nodes ORDER BY id")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            visit(row.get_ref(0)?.as_str()?, row.get(1)?)?;
        }
        Ok(())
    }
    pub(crate) fn value(&self) -> Result<Value> {
        let mut result = json!({"linkScores":null,"linkScoreSummary":self.summary});
        result["linkScores"] = serde_json::to_value(self)?;
        Ok(result)
    }
}

impl serde::Serialize for LinkScores {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.len))?;
        let db = self
            .db
            .lock()
            .map_err(|_| S::Error::custom("Score index lock failed"))?;
        let mut stmt = db
            .prepare("SELECT url,score FROM nodes ORDER BY id")
            .map_err(S::Error::custom)?;
        let mut rows = stmt.query([]).map_err(S::Error::custom)?;
        let mut count = 0;
        while let Some(row) = rows.next().map_err(S::Error::custom)? {
            let url = row
                .get_ref(0)
                .map_err(S::Error::custom)?
                .as_str()
                .map_err(S::Error::custom)?;
            map.serialize_entry(url, &score_json(row.get(1).map_err(S::Error::custom)?))?;
            count += 1;
        }
        if count != self.len {
            return Err(S::Error::custom("Incomplete score index"));
        }
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Captured by bundling and executing the pinned upstream's actual
    // computeLinkScores, linkScoreSummary and UrlFilter functions.
    const UPSTREAM_GRAPHS: &str = r###"[
  {
    "spec": {
      "name": "empty",
      "links": {}
    },
    "expected": {
      "linkScores": {},
      "linkScoreSummary": {
        "pages": 0,
        "top": [],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "single",
      "links": {
        "only": []
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/only": 100
      },
      "linkScoreSummary": {
        "pages": 1,
        "top": [
          {
            "url": "https://example.com/only",
            "score": 100
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "star",
      "links": {
        "hub": [
          "l1",
          "l2",
          "l3",
          "l4"
        ],
        "l1": [
          "hub"
        ],
        "l2": [
          "hub"
        ],
        "l3": [
          "hub"
        ],
        "l4": [
          "hub"
        ]
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/hub": 100,
        "https://example.com/l1": 53.4,
        "https://example.com/l2": 53.4,
        "https://example.com/l3": 53.4,
        "https://example.com/l4": 53.4
      },
      "linkScoreSummary": {
        "pages": 5,
        "top": [
          {
            "url": "https://example.com/hub",
            "score": 100
          },
          {
            "url": "https://example.com/l1",
            "score": 53.4
          },
          {
            "url": "https://example.com/l2",
            "score": 53.4
          },
          {
            "url": "https://example.com/l3",
            "score": 53.4
          },
          {
            "url": "https://example.com/l4",
            "score": 53.4
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "canonical",
      "links": {
        "a": [
          "b"
        ],
        "b": [
          "a",
          "d"
        ],
        "d": [
          "c"
        ],
        "c": [
          "a"
        ]
      },
      "canonical": {
        "d": "a"
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 97.6,
        "https://example.com/d": 70.3,
        "https://example.com/c": 0
      },
      "linkScoreSummary": {
        "pages": 4,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 97.6
          },
          {
            "url": "https://example.com/d",
            "score": 70.3
          },
          {
            "url": "https://example.com/c",
            "score": 0
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "plain-canonical-control",
      "links": {
        "a": [
          "b"
        ],
        "b": [
          "a",
          "d"
        ],
        "d": [
          "c"
        ],
        "c": [
          "a"
        ]
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 98.3,
        "https://example.com/d": 70.2,
        "https://example.com/c": 73.3
      },
      "linkScoreSummary": {
        "pages": 4,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 98.3
          },
          {
            "url": "https://example.com/c",
            "score": 73.3
          },
          {
            "url": "https://example.com/d",
            "score": 70.2
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "alias",
      "links": {
        "a": [
          "old"
        ],
        "old": [
          "a"
        ],
        "b": [
          "a"
        ]
      },
      "redirects": {
        "old": "new"
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/new": 97.9,
        "https://example.com/b": 0
      },
      "linkScoreSummary": {
        "pages": 3,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/new",
            "score": 97.9
          },
          {
            "url": "https://example.com/b",
            "score": 0
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "nofollow",
      "links": {
        "a": [
          "b",
          "!c"
        ],
        "b": [
          "a"
        ],
        "c": [
          "a"
        ]
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 71.3,
        "https://example.com/c": 0
      },
      "linkScoreSummary": {
        "pages": 3,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 71.3
          },
          {
            "url": "https://example.com/c",
            "score": 0
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "statuses",
      "links": {
        "a": [
          "b",
          "gone",
          "out"
        ],
        "b": [
          "a"
        ],
        "gone": [
          "a"
        ],
        "out": [
          "b"
        ]
      },
      "status": {
        "gone": 404,
        "out": 206
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 100
      },
      "linkScoreSummary": {
        "pages": 2,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 100
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "cycle",
      "links": {
        "a": [
          "b"
        ],
        "b": [
          "c"
        ],
        "c": [
          "a"
        ]
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 100,
        "https://example.com/c": 100
      },
      "linkScoreSummary": {
        "pages": 3,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 100
          },
          {
            "url": "https://example.com/c",
            "score": 100
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "alike",
      "links": {
        "a": [
          "b",
          "c"
        ],
        "b": [
          "a",
          "c"
        ],
        "c": [
          "a",
          "b"
        ]
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 100,
        "https://example.com/c": 100
      },
      "linkScoreSummary": {
        "pages": 3,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 100
          },
          {
            "url": "https://example.com/c",
            "score": 100
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "dangling",
      "links": {
        "a": [
          "b",
          "unknown"
        ],
        "b": [
          "c"
        ],
        "c": [],
        "d": []
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 60.1,
        "https://example.com/b": 86.1,
        "https://example.com/c": 100,
        "https://example.com/d": 60.1
      },
      "linkScoreSummary": {
        "pages": 4,
        "top": [
          {
            "url": "https://example.com/c",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 86.1
          },
          {
            "url": "https://example.com/a",
            "score": 60.1
          },
          {
            "url": "https://example.com/d",
            "score": 60.1
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "duplicates-and-self",
      "links": {
        "a": [
          "a",
          "b",
          "b",
          "!c"
        ],
        "b": [
          "a",
          "a"
        ],
        "c": [
          "c",
          "a"
        ]
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 83.3,
        "https://example.com/c": 0
      },
      "linkScoreSummary": {
        "pages": 3,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 83.3
          },
          {
            "url": "https://example.com/c",
            "score": 0
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "redirect-chain",
      "links": {
        "a": [
          "old"
        ],
        "old": [
          "a"
        ],
        "b": [
          "a"
        ],
        "middle": [
          "b"
        ]
      },
      "redirects": {
        "old": "middle",
        "middle": "b"
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 100
      },
      "linkScoreSummary": {
        "pages": 2,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 100
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "normalization",
      "links": {
        "start/?utm_source=x#fragment": [
          "a/?z=2&a=1&utm_medium=x",
          "a/?a=1&z=2",
          "b/?FBCLID=click"
        ],
        "a/?a=1&z=2": [
          "start/?utm_source=y"
        ],
        "b/": [
          "start/"
        ]
      },
      "canonical": {
        "a/?a=1&z=2": "a/?z=2&a=1&gclid=foo"
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/start/": 100,
        "https://example.com/a/?a=1&z=2": 82.4,
        "https://example.com/b/": 58.2
      },
      "linkScoreSummary": {
        "pages": 3,
        "top": [
          {
            "url": "https://example.com/start/",
            "score": 100
          },
          {
            "url": "https://example.com/a/?a=1&z=2",
            "score": 82.4
          },
          {
            "url": "https://example.com/b/",
            "score": 58.2
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "case-and-punctuation",
      "links": {
        "hub": [
          "a",
          "A",
          "a-b",
          "a_b",
          "x.y",
          "a1",
          "a!",
          "a?query=x"
        ],
        "a": [
          "hub"
        ],
        "A": [
          "hub"
        ],
        "a-b": [
          "hub"
        ],
        "a_b": [
          "hub"
        ],
        "x.y": [
          "hub"
        ],
        "a1": [
          "hub"
        ],
        "a!": [
          "hub"
        ],
        "a?query=x": [
          "hub"
        ]
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/hub": 100,
        "https://example.com/a": 41.5,
        "https://example.com/A": 41.5,
        "https://example.com/a-b": 41.5,
        "https://example.com/a_b": 41.5,
        "https://example.com/x.y": 41.5,
        "https://example.com/a1": 41.5,
        "https://example.com/a!": 41.5,
        "https://example.com/a?query=x": 41.5
      },
      "linkScoreSummary": {
        "pages": 9,
        "top": [
          {
            "url": "https://example.com/hub",
            "score": 100
          },
          {
            "url": "https://example.com/a",
            "score": 41.5
          },
          {
            "url": "https://example.com/A",
            "score": 41.5
          },
          {
            "url": "https://example.com/a_b",
            "score": 41.5
          },
          {
            "url": "https://example.com/a-b",
            "score": 41.5
          },
          {
            "url": "https://example.com/a!",
            "score": 41.5
          },
          {
            "url": "https://example.com/a?query=x",
            "score": 41.5
          },
          {
            "url": "https://example.com/a1",
            "score": 41.5
          },
          {
            "url": "https://example.com/x.y",
            "score": 41.5
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "weak-pages",
      "links": {
        "hub": [
          "l0",
          "l1",
          "l2",
          "l3",
          "l4",
          "l5",
          "l6",
          "l7",
          "l8",
          "l9",
          "l10",
          "l11",
          "l12",
          "l13",
          "l14",
          "l15"
        ],
        "l0": [
          "hub"
        ],
        "l1": [
          "hub"
        ],
        "l2": [
          "hub"
        ],
        "l3": [
          "hub"
        ],
        "l4": [
          "hub"
        ],
        "l5": [
          "hub"
        ],
        "l6": [
          "hub"
        ],
        "l7": [
          "hub"
        ],
        "l8": [],
        "l9": [],
        "l10": [],
        "l11": [],
        "l12": [],
        "l13": [],
        "l14": [],
        "l15": []
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/hub": 100,
        "https://example.com/l0": 44.1,
        "https://example.com/l1": 44.1,
        "https://example.com/l2": 44.1,
        "https://example.com/l3": 44.1,
        "https://example.com/l4": 44.1,
        "https://example.com/l5": 44.1,
        "https://example.com/l6": 44.1,
        "https://example.com/l7": 44.1,
        "https://example.com/l8": 44.1,
        "https://example.com/l9": 44.1,
        "https://example.com/l10": 44.1,
        "https://example.com/l11": 44.1,
        "https://example.com/l12": 44.1,
        "https://example.com/l13": 44.1,
        "https://example.com/l14": 44.1,
        "https://example.com/l15": 44.1
      },
      "linkScoreSummary": {
        "pages": 17,
        "top": [
          {
            "url": "https://example.com/hub",
            "score": 100
          },
          {
            "url": "https://example.com/l0",
            "score": 44.1
          },
          {
            "url": "https://example.com/l1",
            "score": 44.1
          },
          {
            "url": "https://example.com/l10",
            "score": 44.1
          },
          {
            "url": "https://example.com/l11",
            "score": 44.1
          },
          {
            "url": "https://example.com/l12",
            "score": 44.1
          },
          {
            "url": "https://example.com/l13",
            "score": 44.1
          },
          {
            "url": "https://example.com/l14",
            "score": 44.1
          },
          {
            "url": "https://example.com/l15",
            "score": 44.1
          },
          {
            "url": "https://example.com/l2",
            "score": 44.1
          }
        ],
        "lowestIndexable": [
          {
            "url": "https://example.com/l9",
            "score": 44.1
          },
          {
            "url": "https://example.com/l8",
            "score": 44.1
          },
          {
            "url": "https://example.com/l7",
            "score": 44.1
          },
          {
            "url": "https://example.com/l6",
            "score": 44.1
          },
          {
            "url": "https://example.com/l5",
            "score": 44.1
          },
          {
            "url": "https://example.com/l4",
            "score": 44.1
          },
          {
            "url": "https://example.com/l3",
            "score": 44.1
          }
        ]
      }
    }
  },
  {
    "spec": {
      "name": "weak-eligibility",
      "links": {
        "hub": [
          "l0",
          "l1",
          "l2",
          "l3",
          "l4",
          "l5",
          "l6",
          "l7",
          "l8",
          "l9",
          "l10",
          "l11",
          "l12",
          "l13",
          "l14",
          "l15",
          "l16",
          "l17",
          "l18",
          "l19"
        ],
        "l0": [
          "hub"
        ],
        "l1": [
          "hub"
        ],
        "l2": [
          "hub"
        ],
        "l3": [
          "hub"
        ],
        "l4": [
          "hub"
        ],
        "l5": [
          "hub"
        ],
        "l6": [
          "hub"
        ],
        "l7": [
          "hub"
        ],
        "l8": [],
        "l9": [],
        "l10": [],
        "l11": [],
        "l12": [],
        "l13": [],
        "l14": [],
        "l15": [],
        "l16": [],
        "l17": [],
        "l18": [],
        "l19": []
      },
      "noindex": [
        "l9"
      ],
      "disallowed": [
        "l10"
      ],
      "isPaginated": [
        "l11"
      ],
      "canonical": {
        "l12": "hub"
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/hub": 100,
        "https://example.com/l0": 43,
        "https://example.com/l1": 43,
        "https://example.com/l2": 43,
        "https://example.com/l3": 43,
        "https://example.com/l4": 43,
        "https://example.com/l5": 43,
        "https://example.com/l6": 43,
        "https://example.com/l7": 43,
        "https://example.com/l8": 43,
        "https://example.com/l9": 43,
        "https://example.com/l10": 43,
        "https://example.com/l11": 43,
        "https://example.com/l12": 43,
        "https://example.com/l13": 43,
        "https://example.com/l14": 43,
        "https://example.com/l15": 43,
        "https://example.com/l16": 43,
        "https://example.com/l17": 43,
        "https://example.com/l18": 43,
        "https://example.com/l19": 43
      },
      "linkScoreSummary": {
        "pages": 21,
        "top": [
          {
            "url": "https://example.com/hub",
            "score": 100
          },
          {
            "url": "https://example.com/l0",
            "score": 43
          },
          {
            "url": "https://example.com/l1",
            "score": 43
          },
          {
            "url": "https://example.com/l10",
            "score": 43
          },
          {
            "url": "https://example.com/l11",
            "score": 43
          },
          {
            "url": "https://example.com/l12",
            "score": 43
          },
          {
            "url": "https://example.com/l13",
            "score": 43
          },
          {
            "url": "https://example.com/l14",
            "score": 43
          },
          {
            "url": "https://example.com/l15",
            "score": 43
          },
          {
            "url": "https://example.com/l16",
            "score": 43
          }
        ],
        "lowestIndexable": [
          {
            "url": "https://example.com/l8",
            "score": 43
          },
          {
            "url": "https://example.com/l7",
            "score": 43
          },
          {
            "url": "https://example.com/l6",
            "score": 43
          },
          {
            "url": "https://example.com/l5",
            "score": 43
          },
          {
            "url": "https://example.com/l4",
            "score": 43
          },
          {
            "url": "https://example.com/l3",
            "score": 43
          },
          {
            "url": "https://example.com/l2",
            "score": 43
          },
          {
            "url": "https://example.com/l19",
            "score": 43
          },
          {
            "url": "https://example.com/l18",
            "score": 43
          },
          {
            "url": "https://example.com/l17",
            "score": 43
          }
        ]
      }
    }
  },
  {
    "spec": {
      "name": "rate-limited",
      "links": {
        "a": [
          "b",
          "slow"
        ],
        "b": [
          "a"
        ],
        "slow": [
          "b"
        ]
      },
      "rateLimited": [
        "slow"
      ]
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 100
      },
      "linkScoreSummary": {
        "pages": 2,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 100
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "alias-canonical",
      "links": {
        "a": [
          "old",
          "c"
        ],
        "old": [
          "a"
        ],
        "b": [
          "a"
        ],
        "c": [
          "old"
        ]
      },
      "redirects": {
        "old": "b"
      },
      "canonical": {
        "old": "a"
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 98.8,
        "https://example.com/b": 100,
        "https://example.com/c": 70.3
      },
      "linkScoreSummary": {
        "pages": 3,
        "top": [
          {
            "url": "https://example.com/b",
            "score": 100
          },
          {
            "url": "https://example.com/a",
            "score": 98.8
          },
          {
            "url": "https://example.com/c",
            "score": 70.3
          }
        ],
        "lowestIndexable": []
      }
    }
  },
  {
    "spec": {
      "name": "canonical-header",
      "links": {
        "a": [
          "b",
          "d"
        ],
        "b": [
          "a"
        ],
        "c": [
          "a"
        ],
        "d": [
          "c"
        ]
      },
      "headerCanonical": {
        "d": "a"
      }
    },
    "expected": {
      "linkScores": {
        "https://example.com/a": 100,
        "https://example.com/b": 73.1,
        "https://example.com/c": 0,
        "https://example.com/d": 73.1
      },
      "linkScoreSummary": {
        "pages": 4,
        "top": [
          {
            "url": "https://example.com/a",
            "score": 100
          },
          {
            "url": "https://example.com/b",
            "score": 73.1
          },
          {
            "url": "https://example.com/d",
            "score": 73.1
          },
          {
            "url": "https://example.com/c",
            "score": 0
          }
        ],
        "lowestIndexable": []
      }
    }
  }
]"###;

    fn contexts(spec: &Value) -> Vec<Context> {
        let root = Url::parse("https://example.com/").unwrap();
        let listed = |field: &str, key: &str| {
            spec[field]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item == key))
        };
        spec["links"].as_object().unwrap().iter().map(|(key,targets)| {
            let url=root.join(key).unwrap();
            let mut html=String::from("<!doctype html><html><head>");
            if let Some(canonical)=spec["canonical"][key].as_str(){html.push_str(&format!("<link rel=\"canonical\" href=\"{}\">",root.join(canonical).unwrap()));}
            if listed("noindex",key){html.push_str("<meta name=\"robots\" content=\"noindex\">");}
            html.push_str("</head><body>");
            for target in targets.as_array().unwrap(){let raw=target.as_str().unwrap();let nofollow=raw.starts_with('!');let href=root.join(raw.trim_start_matches('!')).unwrap();html.push_str(&format!("<a href=\"{href}\" {}>Link</a>",if nofollow{"rel=\"nofollow\""}else{""}));}
            html.push_str("</body></html>");
            let mut context=Context::from_html(url.as_str(),&html);
            context.status=spec["status"][key].as_u64().unwrap_or(200) as u16;
            context.site_pages=vec![json!({"url":url,"rateLimited":listed("rateLimited",key),"isPaginated":listed("isPaginated",key),"disallowed":listed("disallowed",key)})].into();
            if let Some(target)=spec["redirects"][key].as_str(){context.redirect_chain=vec![json!({"url":url,"statusCode":302}),json!({"url":root.join(target).unwrap(),"statusCode":200})];}
            if let Some(target)=spec["headerCanonical"][key].as_str(){context.headers.insert("link".into(),format!("<{}>; rel=\"canonical\"",root.join(target).unwrap()));}
            context
        }).collect()
    }

    #[test]
    fn matches_site_graph_fixtures() {
        let graphs: Value = serde_json::from_str(UPSTREAM_GRAPHS).unwrap();
        let mut differences = Vec::new();
        for case in graphs.as_array().unwrap() {
            let actual = link_score_summary(&contexts(&case["spec"]));
            if actual != case["expected"] {
                differences.push(format!(
                    "{}\nexpected: {}\nactual: {}",
                    case["spec"]["name"], case["expected"], actual
                ));
            }
        }
        assert!(
            differences.is_empty(),
            "{} graph differences:\n{}",
            differences.len(),
            differences.join("\n\n")
        );
    }

    #[test]
    fn configured_normalization_matches_the_actual_crawler_graph() {
        let oracle: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/link-score-filter-reference.json"
        ))
        .unwrap();
        for case in oracle["cases"].as_array().unwrap() {
            let contexts = case["pages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|page| {
                    let mut context = Context::from_html(
                        page["url"].as_str().unwrap(),
                        page["html"].as_str().unwrap(),
                    );
                    context.url_filter_options =
                        serde_json::from_value(case["options"].clone()).unwrap();
                    context.redirect_chain = page["redirectChain"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    context
                })
                .collect::<Vec<_>>();
            assert_eq!(
                link_score_summary(&contexts),
                case["expected"],
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn normalization_preserves_path_case_and_query_semantics() {
        assert_eq!(
            normalize_url("https://EXAMPLE.COM/Path/?z=2&UTM_source=x&a=hello%20world#fragment"),
            "https://example.com/Path/?a=hello+world&z=2"
        );
        assert_eq!(
            normalize_url("https://example.com/Path/"),
            "https://example.com/Path/"
        );
        assert_ne!(
            normalize_url("https://example.com/Path"),
            normalize_url("https://example.com/path")
        );
        assert_eq!(normalize_url("not a URL"), "not a URL");
    }

    #[test]
    fn shared_records_preserve_first_match_and_duplicate_page_position() {
        let mut initial = Context::from_html("https://example.com/a?track=one", "");
        initial.url_filter_options.drop_query_prefixes = vec!["track".into()];
        let inventory = Arc::new(vec![
            json!({"url":"https://example.com/a?track=record", "rateLimited":true}),
            json!({"url":"https://example.com/a", "rateLimited":false}),
        ]);
        initial.site_pages = Arc::clone(&inventory);
        let mut separate = Context::from_html("https://example.com/b", "");
        separate.site_pages = Arc::new(vec![
            json!({"url":"https://example.com/b", "isPaginated":true}),
        ]);
        let mut replacement = Context::from_html("https://example.com/a?track=two", "");
        replacement.site_pages = inventory;
        let contexts = [initial, separate, replacement];

        let pages = pages_from_contexts(&contexts);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].key, "https://example.com/a");
        assert!(std::ptr::eq(pages[0].context, &contexts[2]));
        assert!(pages[0].rate_limited);
        assert_eq!(pages[1].key, "https://example.com/b");
        assert!(!pages[1].eligible);
    }

    #[test]
    fn large_graph_retains_every_node() {
        let n = 10_000;
        let followed: Vec<Vec<usize>> = (0..n)
            .map(|i| (0..20).map(|j| (i * 7 + j * 131) % n).collect())
            .collect();
        let scores = weighted_scores(&followed, &vec![20; n]);
        assert_eq!(scores.len(), n);
        assert!(
            scores
                .iter()
                .all(|score| score.is_finite() && (0.0..=100.0).contains(score))
        );
        assert!(scores.contains(&100.0));
    }
}

#[cfg(test)]
mod ranking_selection_tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn bounded_summary_matches_full_stable_sort_with_ties_and_eligibility() {
        let urls: Vec<_> = (0..256)
            .map(|index| {
                let suffix = ["hi+", "hi-", "hi_", "HI_", "1", "9", "HI&"][index % 7];
                format!("https://example.test/{suffix}/{}", (index * 97) % 256)
            })
            .collect();
        let urls: Vec<_> = urls.iter().map(String::as_str).collect();
        let eligible: Vec<_> = (0..256).map(|row| row % 3 != 0).collect();
        for scores in [
            vec![100.0; urls.len()],
            (0..urls.len())
                .map(|row| ((row * 13) % 17) as f64 / 10.0)
                .collect(),
            (0..urls.len())
                .map(|row| (row % 257) as f64 / 10.0)
                .collect(),
        ] {
            let mut ranked: Vec<_> = urls.iter().enumerate().zip(&scores).collect();
            let map: Map<String, Value> = ranked
                .iter()
                .map(|&((_, &url), &score)| (url.to_owned(), score_json(score)))
                .collect();
            ranked.sort_by(|((_, left), a), ((_, right), b)| {
                b.total_cmp(a).then_with(|| compare_urls(left, right))
            });
            let entry = |((_, &url), &score): ((usize, &&str), &f64)| json!({"url":url,"score":score_json(score)});
            let top: Vec<_> = ranked.iter().take(10).copied().map(entry).collect();
            let shown: HashSet<_> = ranked.iter().take(10).map(|&((_, &url), _)| url).collect();
            let lowest: Vec<_> = ranked
                .iter()
                .rev()
                .filter(|&&((ordinal, &url), score)| {
                    score < ranked[0].1 && !shown.contains(url) && eligible[ordinal]
                })
                .take(10)
                .copied()
                .map(entry)
                .collect();
            let expected = json!({
                "linkScores":map,
                "linkScoreSummary":{"pages":urls.len(),"top":top,"lowestIndexable":lowest}
            });
            let db = LinkIndex::new().unwrap().db;
            for (i, url) in urls.iter().enumerate() {
                db.execute(
                    "INSERT INTO nodes(id,url,eligible,score) VALUES(?1,?2,?3,?4)",
                    params![i, url, eligible[i], scores[i]],
                )
                .unwrap();
            }
            let actual = LinkScores::finish(db, urls.len()).unwrap().value().unwrap();
            assert_eq!(actual.to_string(), expected.to_string());
        }
    }
}
