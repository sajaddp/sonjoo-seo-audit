//! Numeric source-ordered adjacency for exact link scores.

use anyhow::{Context as _, Result};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, Write},
};

const DAMPING: f64 = 0.85;
const TOLERANCE: f64 = 1e-6;
const MAX_ITERATIONS: usize = 50;
const SAME_RANK: f64 = 1e-9;
const EDGE_BUFFER_BYTES: usize = 64 * 1024;
const RESIDENT_EDGES: usize = 32 * 1024 * 1024 / size_of::<u32>();

pub(super) struct Builder {
    rows: Vec<usize>,
    out_degree: Vec<usize>,
    targets: Targets<BufWriter<File>>,
    edge_count: usize,
    resident_edges: usize,
}

enum Targets<T> {
    Memory(Vec<u32>),
    Disk(T),
}

impl Builder {
    pub(super) fn new(nodes: usize) -> Self {
        Self::with_budget(nodes, RESIDENT_EDGES)
    }

    pub(super) fn with_budget(nodes: usize, resident_edges: usize) -> Self {
        let mut rows = Vec::with_capacity(nodes + 1);
        rows.push(0);
        Self {
            rows,
            out_degree: Vec::with_capacity(nodes),
            targets: Targets::Memory(Vec::new()),
            edge_count: 0,
            resident_edges,
        }
    }

    pub(super) fn follow(&mut self, target: u32) -> Result<()> {
        if let Targets::Memory(edges) = &mut self.targets {
            if edges.len() < self.resident_edges {
                edges.push(target);
                self.edge_count += 1;
                return Ok(());
            }
            let file = tempfile::tempfile().context("Creating temporary link graph")?;
            let mut writer = BufWriter::with_capacity(EDGE_BUFFER_BYTES, file);
            for edge in edges.drain(..) {
                writer.write_all(&edge.to_le_bytes())?;
            }
            self.targets = Targets::Disk(writer);
        }
        let Targets::Disk(writer) = &mut self.targets else {
            unreachable!("edge buffer switched to disk");
        };
        writer.write_all(&target.to_le_bytes())?;
        self.edge_count += 1;
        Ok(())
    }

    /// The denominator includes nofollow links, which have no target entry.
    pub(super) fn finish_row(&mut self, out_degree: usize) {
        debug_assert!(self.edge_count - self.rows.last().unwrap() <= out_degree);
        self.rows.push(self.edge_count);
        self.out_degree.push(out_degree);
    }

    pub(super) fn scores(self) -> Result<Vec<f64>> {
        let mut graph = self.finish()?;
        graph.ranks().map(rescale)
    }

    fn finish(self) -> Result<Graph> {
        let targets = match self.targets {
            Targets::Memory(edges) => Targets::Memory(edges),
            Targets::Disk(writer) => Targets::Disk(BufReader::with_capacity(
                EDGE_BUFFER_BYTES,
                writer.into_inner().map_err(|error| error.into_error())?,
            )),
        };
        Ok(Graph {
            rows: self.rows,
            out_degree: self.out_degree,
            targets,
        })
    }
}

struct Graph {
    rows: Vec<usize>,
    out_degree: Vec<usize>,
    targets: Targets<BufReader<File>>,
}

impl Graph {
    fn ranks(&mut self) -> Result<Vec<f64>> {
        let rows = &self.rows;
        let degrees = &self.out_degree;
        iterate(degrees, |rank, next| {
            match &mut self.targets {
                Targets::Memory(edges) => {
                    for (from, row) in rows.windows(2).enumerate() {
                        if row[0] != row[1] {
                            let share = (DAMPING * rank[from]) / degrees[from] as f64;
                            for &target in &edges[row[0]..row[1]] {
                                next[target as usize] += share;
                            }
                        }
                    }
                }
                Targets::Disk(reader) => {
                    reader.rewind().context("Rewinding temporary link graph")?;
                    let mut edge = [0; size_of::<u32>()];
                    for (from, row) in rows.windows(2).enumerate() {
                        if row[0] != row[1] {
                            let share = (DAMPING * rank[from]) / degrees[from] as f64;
                            for _ in row[0]..row[1] {
                                reader
                                    .read_exact(&mut edge)
                                    .context("Reading temporary link graph")?;
                                *next
                                    .get_mut(u32::from_le_bytes(edge) as usize)
                                    .context("Invalid temporary link graph target")? += share;
                            }
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

fn iterate(
    out_degree: &[usize],
    mut scatter: impl FnMut(&[f64], &mut [f64]) -> Result<()>,
) -> Result<Vec<f64>> {
    let n = out_degree.len();
    if n == 0 {
        return Ok(Vec::new());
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
        scatter(&rank, &mut next)?;
        let change: f64 = next.iter().zip(&rank).map(|(a, b)| (a - b).abs()).sum();
        std::mem::swap(&mut rank, &mut next);
        if change < TOLERANCE {
            break;
        }
    }
    Ok(rank)
}

fn rescale(rank: Vec<f64>) -> Vec<f64> {
    let n = rank.len();
    if n == 0 {
        return rank;
    }
    let max = rank.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min = rank.iter().copied().fold(f64::INFINITY, f64::min);
    let floor = (1.0 - DAMPING) / n as f64;
    let flat = n == 1 || max - min <= SAME_RANK;
    rank.into_iter()
        .map(|value| {
            let raw = if flat {
                100.0
            } else {
                (100.0 * (value / floor).ln()) / (max / floor).ln()
            };
            (raw.clamp(0.0, 100.0) * 10.0).round() / 10.0
        })
        .collect()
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
    let mut builder = Builder::new(out_degree.len());
    for (targets, &degree) in followed.iter().zip(out_degree) {
        for &target in targets {
            builder.follow(u32::try_from(target).unwrap()).unwrap();
        }
        builder.finish_row(degree);
    }
    builder.scores().unwrap()
}

#[cfg(test)]
mod tests;
