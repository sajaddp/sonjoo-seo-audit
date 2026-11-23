#!/usr/bin/env bash
set -euo pipefail
project_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
reference_dir="${1:-$project_dir/.reference}"
reference_commit="$(cat "$project_dir/reference/COMMIT")"
if [[ ! -d "$reference_dir/.git" ]]; then
  git clone https://github.com/seo-skills/seo-audit-skill.git "$reference_dir"
fi
git -C "$reference_dir" diff --quiet
git -C "$reference_dir" diff --cached --quiet
git -C "$reference_dir" checkout --detach "$reference_commit"
cp "$project_dir/reference/package-lock.json" "$reference_dir/package-lock.json"
(cd "$reference_dir" && npm ci --ignore-scripts --no-audit --no-fund && npm run rebuild:cli && npm run build && npm run typecheck && npm run test:run)
printf 'Pinned reference is ready at %s\n' "$reference_dir"
