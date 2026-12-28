import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { base as siteBase, repo as repository } from '../site.config.mjs';

const sourceDirectory = new URL('../../', import.meta.url);
const outputDirectory = new URL('../src/content/docs/', import.meta.url);

// The repository's docs directory is the source for these public pages.
const pages = [
  {
    source: '../SUPPORT.md',
    slug: 'support',
    title: 'Support Sonjoo development',
    description: 'Choose a donation network and verify the wallet address, supported assets and fee currency before sending a donation to Sonjoo.',
  },
  {
    source: 'DEVELOPMENT.md',
    slug: 'development',
    title: 'Develop Sonjoo locally',
    description: 'Build Sonjoo from source, run the Rust and browser test suites, and work on the dashboard and the bundled Sonjoo audit skill.',
  },
  {
    source: 'RULE_VALIDATION.md',
    slug: 'rule-validation',
    title: 'Independent rule validation',
    description: 'Explore the Sonjoo rule validation lab, its fixture strategy and coverage gates, and the commands to verify audit results.',
  },
  {
    source: 'METHODOLOGY.md',
    section: 'guides',
    slug: 'methodology',
    title: 'Audit & Validation Methodology',
    description: 'Learn how Sonjoo collects evidence, validates rule outcomes, scores audit health, and measures resource use and uncertainty.',
  },
  {
    source: 'SCORING.md',
    section: 'guides',
    slug: 'scoring-methodology',
    title: 'Technical website audit-health scoring',
    description: 'See how Sonjoo weighs applicable measurements, presents provisional scores, and compares audit health across saved reports.',
  },
  {
    source: 'CRAWL_BENCHMARK.md',
    slug: 'crawl-benchmark',
    title: 'Crawl benchmark lab',
    description: 'Reproduce large Sonjoo crawl benchmarks, inspect memory and recovery results, and interpret the limits of each workload.',
  },
  {
    source: 'INVENTORY_BENCHMARK.md',
    slug: 'inventory-benchmark',
    title: 'Audit Studio interactions on 50,000 saved URLs',
    description: 'Compare search, filtering and sorting times for 50,000 saved URLs in Sonjoo Audit Studio and reproduce the measurements in Chromium.',
  },
];

const targets = new Map([
  ...pages.map(({ source, section = 'contribute', slug }) => [source, `${siteBase}/${section}/${slug}/`]),
  ['site/src/content/docs/ai/agent-skills.md#verify-the-package-in-a-client', `${siteBase}/ai/agent-skills/#verify-the-package-in-a-client`],
  ['METHODOLOGY.md#http-benchmark-on-linux', `${siteBase}/guides/methodology/#http-benchmark-on-linux`],
  ['crawl-benchmark.csv', `${repository}/blob/main/docs/crawl-benchmark.csv`],
  ['inventory-benchmark.csv', `${repository}/blob/main/docs/inventory-benchmark.csv`],
  ['CI.md', `${repository}/blob/main/docs/CI.md`],
  ['../DESIGN.md', `${repository}/blob/main/DESIGN.md`],
  ['SCORING_RULE_EVIDENCE.md', `${repository}/blob/main/docs/SCORING_RULE_EVIDENCE.md`],
  ['examples/README.md', `${repository}/blob/main/docs/examples/README.md`],
  ['../assets/audit/checks.tsv', `${repository}/blob/main/assets/audit/checks.tsv`],
  ...['verify_audit.py', 'measure_cgroup.py'].map((name) => {
    const path = `tests/fixtures/crawl_benchmark/${name}`;
    return [`../${path}`, `${repository}/blob/main/${path}`];
  }),
  ['../tests/fixtures/rule_validation/README.md', `${repository}/blob/main/tests/fixtures/rule_validation/README.md`],
  ['../tests/rule_validation.rs', `${repository}/blob/main/tests/rule_validation.rs`],
  ['../scripts/verify_rule_validation.py', `${repository}/blob/main/scripts/verify_rule_validation.py`],
  ['../src/engine/scoring.rs', `${repository}/blob/main/src/engine/scoring.rs`],
  ['../src/browser.rs', `${repository}/blob/main/src/browser.rs`],
  ['../src/context.rs', `${repository}/blob/main/src/context.rs`],
]);

for (const { source, section = 'contribute', slug, title, description } of pages) {
  const markdown = readFileSync(new URL(source, sourceDirectory), 'utf8');
  const firstHeading = /^# [^\r\n]+(?:\r?\n)+/;
  if (!firstHeading.test(markdown)) {
    throw new Error(`Expected a top-level heading in docs/${source}`);
  }

  let body = markdown.replace(firstHeading, '');
  if (source === '../SUPPORT.md') {
    body = body.replace('](LICENSE)', `](${repository}/blob/main/LICENSE)`)
      .replace('](docs/RELEASING.md#install-the-dashboard)', `](${siteBase}/start/install/#open-the-dashboard)`)
      .replaceAll('](docs/site/public/donations/', `](${siteBase}/donations/`);
  }
  for (const [link, target] of targets) {
    body = body.replaceAll(`](${link})`, `](${target})`);
  }

  const content = `---\ntitle: ${JSON.stringify(title)}\ndescription: ${JSON.stringify(description)}\n---\n\n${body}`;
  const sectionDirectory = new URL(`${section}/`, outputDirectory);
  mkdirSync(sectionDirectory, { recursive: true });
  const destination = new URL(`${slug}.md`, sectionDirectory);
  if (!existsSync(destination) || readFileSync(destination, 'utf8') !== content) {
    writeFileSync(destination, content);
  }
}
