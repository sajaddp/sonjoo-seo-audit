#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
verified=$(mktemp -d)
trap 'rm -rf -- "$verified"' EXIT

version=$(lean --version)
printf '%s\n' "$version"
pin=$(<lean-toolchain)
[[ "$version" == "Lean (version ${pin##*:v},"* ]] || { echo "Expected $pin" >&2; exit 1; }
lean --trust=0 -DwarningAsError=true --run AdaptiveMemory.lean "$verified/arithmetic.rs" \
    | tee "$verified/axioms.txt"

for theorem in ledger_limits initial_valid reserve_exact reserve_pair_exact release_exact release_pair_exact \
    paired_release_exists accepted_addition_fits admitted_release_exists \
    step_preserves target_effective_iff_drained execution_bound reference_execution_bound; do
    if ! grep -Fxq "'SonjooMemory.$theorem' depends on axioms: [propext, Classical.choice, Quot.sound]" "$verified/axioms.txt" \
        && ! grep -Fxq "'SonjooMemory.$theorem' depends on axioms: [propext]" "$verified/axioms.txt" \
        && ! grep -Fxq "'SonjooMemory.$theorem' does not depend on any axioms" "$verified/axioms.txt"; then
        printf 'Missing or unexpected axiom report for %s\n' "$theorem" >&2
        exit 1
    fi
done
if grep -qw sorryAx "$verified/axioms.txt"; then
    exit 1
fi
diff -u ../src/resource/arithmetic.rs "$verified/arithmetic.rs"
