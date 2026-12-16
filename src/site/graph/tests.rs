use super::*;

#[test]
fn disk_tiles_preserve_rank_bits_under_neighbor_permutation() {
    for n in [0, 1, 2, 33, 513] {
        let mut baseline = vec![Vec::new(); n];
        let mut out_degree = vec![0; n];
        for (from, targets) in baseline.iter_mut().enumerate() {
            for j in 0..(from * 7 % 23) {
                let target = (from * 11 + j * 29) % n;
                out_degree[from] += 1;
                // Keep occurrences in the denominator even when nofollow.
                if (from + j) % 4 != 0 {
                    targets.push(target);
                    if j % 3 == 0 {
                        targets.push(target);
                        out_degree[from] += 1;
                    }
                }
            }
        }
        let expected = reference_ranks(&baseline, &out_degree);
        for width in [TILE, 1, 11] {
            let mut builder = Builder::with_width(n, width).unwrap();
            for (targets, degree) in baseline.iter().zip(&out_degree) {
                for &target in targets.iter().rev() {
                    builder.follow(target).unwrap();
                }
                builder.finish_row(*degree).unwrap();
            }
            let mut stream = builder.finish().unwrap().ranks().unwrap();
            let actual: Vec<_> = (0..n)
                .map(|_| f64::from_bits(number(&mut stream).unwrap()))
                .collect();
            assert!(
                actual
                    .iter()
                    .zip(&expected)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
            assert_eq!(actual.len(), expected.len());
        }
    }
}

#[test]
fn disk_graph_reports_truncation_and_invalid_node_ids() {
    let mut builder = Builder::new(2).unwrap();
    builder.follow(1).unwrap();
    builder.finish_row(1).unwrap();
    builder.finish_row(0).unwrap();
    let mut graph = builder.finish().unwrap();
    graph.edges.get_mut().set_len(0).unwrap();
    assert!(graph.ranks().is_err());
    let mut builder = Builder::new(1).unwrap();
    assert!(builder.follow(10).is_err());
    assert!(builder.finish().is_err());
}

#[test]
fn dense_multigraph_keeps_each_contribution() {
    let n = 128;
    let followed: Vec<Vec<_>> = (0..n)
        .map(|src| {
            (0..n)
                .flat_map(|to| std::iter::repeat_n(to, 1 + (src * to) % 3))
                .collect()
        })
        .collect();
    let degrees: Vec<_> = followed
        .iter()
        .enumerate()
        .map(|(i, row)| row.len() + i % 4)
        .collect();
    let expected = reference_ranks(&followed, &degrees);
    let mut b = Builder::with_width(n, 17).unwrap();
    for (row, &degree) in followed.iter().zip(&degrees) {
        for &target in row {
            b.follow(target).unwrap();
        }
        b.finish_row(degree).unwrap();
    }
    let mut raw = b.finish().unwrap().ranks().unwrap();
    for value in expected {
        assert_eq!(number(&mut raw).unwrap(), value.to_bits());
    }
}
