//! Stable external scatter. A target belongs to one tile. Within each tile
//! contributions are visited in source order, including repeated edges.
use anyhow::{ensure, Context as _, Result};
use rusqlite::{params, Connection};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};

const DAMPING: f64 = 0.85;
const TOLERANCE: f64 = 1e-6;
const MAX_ITERATIONS: usize = 50;
const SAME_RANK: f64 = 1e-9;
const TILE: usize = 1024 * 1024;
const BUFFER: usize = 64 * 1024;

pub(super) struct Builder {
    db: Connection,
    degrees: BufWriter<File>,
    nodes: usize,
    source: usize,
    followed: usize,
    width: usize,
}

fn writer() -> Result<BufWriter<File>> {
    Ok(BufWriter::with_capacity(BUFFER, tempfile::tempfile()?))
}
fn reader(output: BufWriter<File>) -> Result<BufReader<File>> {
    let mut file = output.into_inner().map_err(|e| e.into_error())?;
    file.rewind()?;
    Ok(BufReader::with_capacity(BUFFER, file))
}
fn number(input: &mut impl Read) -> Result<u64> {
    let mut bytes = [0; 8];
    input
        .read_exact(&mut bytes)
        .context("Reading temporary link graph")?;
    Ok(u64::from_le_bytes(bytes))
}
fn offset(i: usize) -> Result<u64> {
    u64::try_from(i)?
        .checked_mul(8)
        .context("Link graph offset overflow")
}

impl Builder {
    pub(super) fn new(nodes: usize) -> Result<Self> {
        Self::with_width(nodes, TILE)
    }
    fn with_width(nodes: usize, width: usize) -> Result<Self> {
        ensure!(width > 0, "Empty link graph tile");
        let db = Connection::open("")?;
        db.execute_batch(
            "PRAGMA cache_size=-2048; PRAGMA temp_store=FILE; PRAGMA mmap_size=0;
           CREATE TABLE edge(tile INTEGER, source INTEGER, target INTEGER);
           CREATE INDEX ordered ON edge(tile,source,target); BEGIN",
        )?;
        Ok(Self {
            db,
            degrees: writer()?,
            nodes,
            source: 0,
            followed: 0,
            width,
        })
    }

    pub(super) fn follow(&mut self, target: usize) -> Result<()> {
        ensure!(target < self.nodes, "Invalid temporary link graph target");
        self.db
            .prepare_cached("INSERT INTO edge VALUES (?1,?2,?3)")?
            .execute(params![target / self.width, self.source, target])?;
        self.followed = self
            .followed
            .checked_add(1)
            .context("Link count overflow")?;
        Ok(())
    }

    pub(super) fn finish_row(&mut self, out_degree: usize) -> Result<()> {
        ensure!(
            self.source < self.nodes && self.followed <= out_degree,
            "Invalid link graph degree"
        );
        self.degrees
            .write_all(&u64::try_from(out_degree)?.to_le_bytes())?;
        self.source += 1;
        self.followed = 0;
        Ok(())
    }

    fn finish(self) -> Result<Graph> {
        ensure!(
            self.source == self.nodes && self.followed == 0,
            "Incomplete link graph"
        );
        self.db.execute_batch("COMMIT")?;
        let mut edges = writer()?;
        // Group equal source/target pairs only for storage. Repeated additions
        // cannot be replaced by a multiply without changing floating-point bits.
        let mut stmt=self.db.prepare("SELECT source,target,count(*) FROM edge GROUP BY tile,source,target ORDER BY tile,source,target")?;
        let mut rows = stmt.query([])?;
        let mut groups = 0usize;
        while let Some(row) = rows.next()? {
            for i in 0..3 {
                edges.write_all(&row.get::<_, u64>(i)?.to_le_bytes())?;
            }
            groups = groups.checked_add(1).context("Link group overflow")?;
        }
        Ok(Graph {
            nodes: self.nodes,
            width: self.width,
            edges: reader(edges)?,
            degrees: reader(self.degrees)?,
            groups,
        })
    }
    pub(super) fn scores(self, mut emit: impl FnMut(usize, f64) -> Result<()>) -> Result<()> {
        let n = self.nodes;
        if n == 0 {
            self.finish()?;
            return Ok(());
        }
        let mut rank = self.finish()?.ranks()?;
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for _ in 0..n {
            let value = f64::from_bits(number(&mut rank)?);
            min = min.min(value);
            max = max.max(value);
        }
        rank.rewind()?;
        let floor = (1.0 - DAMPING) / n as f64;
        for i in 0..n {
            let value = f64::from_bits(number(&mut rank)?);
            let raw = if n == 1 || max - min <= SAME_RANK {
                100.0
            } else {
                (100.0 * (value / floor).ln()) / (max / floor).ln()
            };
            emit(i, (raw.clamp(0.0, 100.0) * 10.0).round() / 10.0)?;
        }
        Ok(())
    }
}

struct Graph {
    nodes: usize,
    width: usize,
    degrees: BufReader<File>,
    edges: BufReader<File>,
    groups: usize,
}

impl Graph {
    fn ranks(&mut self) -> Result<BufReader<File>> {
        let n = self.nodes;
        let mut initial = writer()?;
        for _ in 0..n {
            initial.write_all(&(1.0 / n as f64).to_le_bytes())?;
        }
        let mut rank = reader(initial)?;
        if n == 0 {
            return Ok(rank);
        }
        let mut tile = vec![0.0; n.min(self.width)];
        for _ in 0..MAX_ITERATIONS {
            self.degrees.rewind()?;
            let mut shares = writer()?;
            let mut dangling = 0.0;
            for _ in 0..n {
                let value = f64::from_bits(number(&mut rank)?);
                let degree = number(&mut self.degrees)?;
                let share = if degree == 0 {
                    dangling += value;
                    0.0
                } else {
                    (DAMPING * value) / degree as f64
                };
                shares.write_all(&share.to_le_bytes())?;
            }
            let mut shares = reader(shares)?;
            let base = (1.0 - DAMPING) / n as f64 + (DAMPING * dangling) / n as f64;
            let mut next = writer()?;
            rank.rewind()?;
            self.edges.rewind()?;
            let mut groups = self.groups;
            let mut edge = None;
            let mut change = 0.0;
            for start in (0..n).step_by(self.width) {
                let len = self.width.min(n - start);
                tile[..len].fill(base);
                let mut last = None;
                let mut share = 0.0;
                while groups > 0 {
                    let (source, target, count) = match edge {
                        Some(e) => e,
                        None => (
                            usize::try_from(number(&mut self.edges)?)?,
                            usize::try_from(number(&mut self.edges)?)?,
                            number(&mut self.edges)?,
                        ),
                    };
                    ensure!(
                        source < n && target >= start && target < n && count > 0,
                        "Invalid link graph record"
                    );
                    if target - start >= len {
                        edge = Some((source, target, count));
                        break;
                    }
                    if last != Some(source) {
                        if last.is_none_or(|i| i + 1 != source) {
                            let pos = offset(source)?;
                            let current = shares.stream_position()?;
                            if let Ok(diff) = i64::try_from(i128::from(pos) - i128::from(current)) {
                                shares.seek_relative(diff)?;
                            } else {
                                shares.seek(SeekFrom::Start(pos))?;
                            }
                        }
                        share = f64::from_bits(number(&mut shares)?);
                        last = Some(source);
                    }
                    for _ in 0..count {
                        tile[target - start] += share;
                    }
                    edge = None;
                    groups -= 1;
                }
                for &value in &tile[..len] {
                    change += (value - f64::from_bits(number(&mut rank)?)).abs();
                    next.write_all(&value.to_le_bytes())?;
                }
            }
            ensure!(groups == 0, "Unconsumed link graph edges");
            rank = reader(next)?;
            if change < TOLERANCE {
                break;
            }
        }
        Ok(rank)
    }
}
#[cfg(test)]
fn reference_ranks(followed: &[Vec<usize>], out_degree: &[usize]) -> Vec<f64> {
    let n = out_degree.len();
    if n == 0 {
        return Vec::new();
    }
    let mut rank = vec![1.0 / n as f64; n];
    let mut next = vec![0.0; n];
    for _ in 0..MAX_ITERATIONS {
        let dangling: f64 = rank
            .iter()
            .zip(out_degree)
            .filter(|(_, degree)| **degree == 0)
            .map(|(rank, _)| rank)
            .sum();
        next.fill((1.0 - DAMPING) / n as f64 + (DAMPING * dangling) / n as f64);
        for from in 0..n {
            if out_degree[from] == 0 {
                continue;
            }
            let share = (DAMPING * rank[from]) / out_degree[from] as f64;
            for target in &followed[from] {
                next[*target] += share;
            }
        }
        let change: f64 = next.iter().zip(&rank).map(|(a, b)| (a - b).abs()).sum();
        std::mem::swap(&mut rank, &mut next);
        if change < TOLERANCE {
            break;
        }
    }
    rank
}

#[cfg(test)]
pub(super) fn weighted_scores(followed: &[Vec<usize>], out_degree: &[usize]) -> Vec<f64> {
    let mut builder = Builder::new(out_degree.len()).unwrap();
    for (targets, &degree) in followed.iter().zip(out_degree) {
        for &target in targets {
            builder.follow(target).unwrap();
        }
        builder.finish_row(degree).unwrap();
    }
    let mut scores = Vec::new();
    builder
        .scores(|_, score| {
            scores.push(score);
            Ok(())
        })
        .unwrap();
    scores
}

#[cfg(test)]
mod tests;
