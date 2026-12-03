import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { base as siteBase, repo as repository } from '../site.config.mjs';

const sourceDirectory = new URL('../../', import.meta.url);
const outputDirectory = new URL('../src/content/docs/contribute/', import.meta.url);

// These contributor documents are maintained in the repository's docs directory.
const pages = [
  {
    source: 'DEVELOPMENT.md',
    slug: 'development',
    title: 'Develop Sonjoo',
    description: 'Build Sonjoo, run the Rust and browser test suites, and work on the dashboard and agent skill.',
  },
  {
    source: 'RULE_VALIDATION.md',
    slug: 'rule-validation',
    title: 'Independent rule validation',
    description: 'Understand the Sonjoo rule validation test lab, fixture strategy, coverage gates, and verification commands.',
  },
  {
    source: 'CRAWL_BENCHMARK.md',
    slug: 'crawl-benchmark',
    title: 'Crawl benchmark lab',
    description: 'Reproduce Sonjoo large crawl benchmarks, inspect memory and recovery results, and interpret workload limits.',
  },
];

const targets = new Map([
  ...pages.map(({ source, slug }) => [source, `${siteBase}/contribute/${slug}/`]),
  ['AGENT_SKILLS.md#verify-the-package-in-a-client', `${siteBase}/ai/agent-skills/#verify-the-package-in-a-client`],
  ['todo.md', `${repository}/blob/main/docs/todo.md`],
  ['CI.md', `${repository}/blob/main/docs/CI.md`],
  ['benchmark-results/v1.2.1-comparison.md', `${repository}/blob/main/docs/benchmark-results/v1.2.1-comparison.md`],
  ['benchmark-results/algorithm-rust-follow-up.md', `${repository}/blob/main/docs/benchmark-results/algorithm-rust-follow-up.md`],
  ['benchmark-results/storage-follow-up.md', `${repository}/blob/main/docs/benchmark-results/storage-follow-up.md`],
  ['benchmark-results/out-of-core-follow-up.md', `${repository}/blob/main/docs/benchmark-results/out-of-core-follow-up.md`],
  ['benchmark-results/graph-report-follow-up.md', `${repository}/blob/main/docs/benchmark-results/graph-report-follow-up.md`],
  ['benchmark-results/final-independent-audit.md', `${repository}/blob/main/docs/benchmark-results/final-independent-audit.md`],
  ['benchmark-results/task-5-acceptance-audit.md', `${repository}/blob/main/docs/benchmark-results/task-5-acceptance-audit.md`],
  ['EEAT_GEO_EVIDENCE_REVIEW.md', `${repository}/blob/main/docs/EEAT_GEO_EVIDENCE_REVIEW.md`],
  ['../tests/fixtures/rule_validation/README.md', `${repository}/blob/main/tests/fixtures/rule_validation/README.md`],
  ['../tests/fixtures/crawl_benchmark/baselines/', `${repository}/tree/main/tests/fixtures/crawl_benchmark/baselines`],
]);

mkdirSync(outputDirectory, { recursive: true });

for (const { source, slug, title, description } of pages) {
  const markdown = readFileSync(new URL(source, sourceDirectory), 'utf8');
  const firstHeading = /^# [^\r\n]+(?:\r?\n)+/;
  if (!firstHeading.test(markdown)) {
    throw new Error(`Expected a top-level heading in docs/${source}`);
  }

  let body = markdown.replace(firstHeading, '');
  for (const [link, target] of targets) {
    body = body.replaceAll(`](${link})`, `](${target})`);
  }

  const content = `---\ntitle: ${JSON.stringify(title)}\ndescription: ${JSON.stringify(description)}\n---\n\n${body}`;
  const destination = new URL(`${slug}.md`, outputDirectory);
  if (!existsSync(destination) || readFileSync(destination, 'utf8') !== content) {
    writeFileSync(destination, content);
  }
}
