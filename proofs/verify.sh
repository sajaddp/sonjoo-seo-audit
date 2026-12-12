#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
verified=$(mktemp -d)
trap 'rm -rf -- "$verified"' EXIT

lean --version
lean --trust=0 -DwarningAsError=true --run AdaptiveMemory.lean "$verified/arithmetic.rs" \
    | tee "$verified/axioms.txt"

for theorem in reserve_exact reserve_pair_exact release_exact accepted_addition_fits admitted_release_exists \
    step_preserves target_effective_iff_drained execution_bound; do
    if ! grep -Fxq "'SonjooMemory.$theorem' depends on axioms: [propext, Classical.choice, Quot.sound]" "$verified/axioms.txt" \
        && ! grep -Fxq "'SonjooMemory.$theorem' does not depend on any axioms" "$verified/axioms.txt"; then
        printf 'Missing or unexpected axiom report for %s\n' "$theorem" >&2
        exit 1
    fi
done
if grep -qw sorryAx "$verified/axioms.txt"; then
    exit 1
fi
diff -u ../src/resource/arithmetic.rs "$verified/arithmetic.rs"
