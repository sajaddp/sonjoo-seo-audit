use super::*;

#[test]
fn memory_and_disk_graphs_preserve_rank_bits_under_neighbor_permutation() {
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
        for budget in [usize::MAX, 0, 11] {
            let mut builder = Builder::with_budget(n, budget);
            for (targets, degree) in baseline.iter().zip(&out_degree) {
                for &target in targets.iter().rev() {
                    builder.follow(u32::try_from(target).unwrap()).unwrap();
                }
                builder.finish_row(*degree);
            }
            let actual = builder.finish().unwrap().ranks().unwrap();
            assert!(actual
                .iter()
                .zip(&expected)
                .all(|(a, b)| a.to_bits() == b.to_bits()));
            assert_eq!(actual.len(), expected.len());
        }
    }
}

#[test]
fn disk_graph_reports_truncation_and_invalid_node_ids() {
    let mut builder = Builder::with_budget(2, 0);
    builder.follow(1).unwrap();
    builder.finish_row(1);
    builder.finish_row(0);
    let mut graph = builder.finish().unwrap();
    let Targets::Disk(reader) = &mut graph.targets else {
        panic!("graph did not spill")
    };
    reader.get_mut().set_len(0).unwrap();
    assert!(graph.ranks().is_err());

    let mut builder = Builder::with_budget(1, 0);
    builder.follow(10).unwrap();
    builder.finish_row(1);
    assert!(builder.finish().unwrap().ranks().is_err());
}
