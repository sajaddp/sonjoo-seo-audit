#!/usr/bin/env bash
# Manual GitHub-hosted run. Keep both builds and all measurements on one machine.
set -euo pipefail
out=${SONJOO_BENCH_OUTPUT:?}
python=${RUNNER_TEMP:?}/observer/bin/python
chrome=/opt/google/chrome/chrome
fixtures="$PWD/tests/fixtures/crawl_benchmark"
base=$(git merge-base HEAD origin/main)
mkdir -p "$out"
{
    uname -a
    rustc -Vv
    "$chrome" --version
    "$python" --version
    sha256sum "$fixtures"/{generator.py,scenarios.json,verify_audit.py,measure_cgroup.py}
} > "$out/environment.txt"

# Only systemd needs elevation. The observer, application and browser run as the runner.
observe() {
    sudo systemd-run --quiet --wait --pipe --collect --uid="$(id -u)" \
        --property=Delegate=memory --property=DelegateSubgroup=observer \
        --working-directory="$PWD" --setenv="HOME=$HOME" \
        --setenv="SONJOO_CHROMIUM=$chrome" --setenv=SONJOO_PROCESS_MEMORY_BYTES=2147483648 \
        "$python" "$fixtures/measure_cgroup.py" "$@"
}

measure() {
    local dir="$RUNNER_TEMP/$label-$1" evidence="$out/$label/$1" rc=0
    shift
    observe --binary "$RUNNER_TEMP/$label/sonjoo" --work "$dir" "$@" || rc=$?
    # Retain evidence, not the multi-gigabyte databases and generated reports.
    mkdir "$evidence"
    for file in starts limits.json samples.jsonl cgroup.json run/receipt.json run/process.log; do
        if [[ -f $dir/$file ]]; then cp "$dir/$file" "$evidence/"; fi
    done
    if (( rc )); then return "$rc"; fi
    rm -rf -- "$dir/run"
}

for label in before after; do
    rev=$GITHUB_SHA
    if [[ $label == before ]]; then
        [[ $base != "$GITHUB_SHA" ]] || continue
        rev=$base
    fi
    echo "::group::Build $label ($rev)"
    source_dir="$RUNNER_TEMP/$label"
    mkdir "$source_dir" "$out/$label"
    git archive "$rev" | tar -x -C "$source_dir"
    cargo build --locked --release --bin sonjoo --manifest-path "$source_dir/Cargo.toml" --target-dir "$PWD/target"
    cp target/release/sonjoo "$source_dir/sonjoo"
    echo "$rev" > "$out/$label/commit.txt"
    (cd "$source_dir" && sha256sum Cargo.lock sonjoo) > "$out/$label/SHA256SUMS"
    echo "::endgroup::"
    measure render --pages 5 --render
    measure render-512 --pages 5 --render --worker-budget-bytes 536870912
    measure static-1000 --pages 1000
    measure static-10001 --pages 10001
done
