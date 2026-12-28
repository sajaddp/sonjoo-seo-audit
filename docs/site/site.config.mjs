export const site = 'https://sajaddehshiri.ir';
export const base = '/sonjoo-seo-audit';
export const repo = 'https://github.com/sajaddp/sonjoo-seo-audit';

// Public category routes. The rule sync verifies these against the runtime registry.
export const ruleCategories = [
  ['core', 'Page basics'],
  ['technical', 'Site infrastructure'],
  ['perf', 'Speed and loading'],
  ['links', 'Links'],
  ['images', 'Images'],
  ['security', 'Connection and security'],
  ['crawl', 'Discovery and indexing'],
  ['schema', 'Structured data'],
  ['a11y', 'Accessibility'],
  ['content', 'Page content'],
  ['social', 'Social previews'],
  ['eeat', 'E-E-A-T Evidence'],
  ['url', 'URLs'],
  ['mobile', 'Mobile layout'],
  ['i18n', 'Language and locale'],
  ['legal', 'Policy signals'],
  ['js', 'Rendered content'],
  ['redirect', 'Redirects'],
  ['htmlval', 'HTML structure'],
  ['geo', 'AI Search Evidence (GEO)'],
].map(([id, name]) => ({ id, name, slug: 'features/rules/' + id }));

export const sidebar = [
  {
    label: 'Get started',
    collapsed: true,
    items: [
      { label: 'Introduction', slug: '' },
      { label: 'Install Sonjoo', slug: 'start/install' },
      { label: 'First audit', slug: 'start/first-audit' },
      { label: 'Compare SEO tools', slug: 'compare/seo-audit-tools' },
    ],
  },
  {
    label: 'Guides',
    collapsed: true,
    items: [
      { label: 'Audit and crawl', slug: 'guides/audit-and-crawl' },
      { label: 'Reports and coverage', slug: 'guides/reports-and-coverage' },
      { label: 'Methodology', slug: 'guides/methodology' },
      { label: 'Scoring methodology', slug: 'guides/scoring-methodology' },
      { label: 'CI gates', slug: 'guides/ci-gates' },
    ],
  },
  {
    label: 'CLI',
    collapsed: true,
    items: [
      { label: 'Command reference', slug: 'cli/commands' },
      { label: 'Configuration', slug: 'cli/configuration' },
      { label: 'Exports', slug: 'cli/exports' },
      { label: 'Exit codes', slug: 'cli/exit-codes' },
    ],
  },
  {
    label: 'Local HTTP API',
    collapsed: true,
    items: [
      { label: 'Quickstart', slug: 'api/quickstart' },
      { label: 'Authentication', slug: 'api/authentication' },
      { label: 'Runs and findings', slug: 'api/runs-and-findings' },
      { label: 'API reference', slug: 'api/reference' },
      { label: 'Evidence and exports', slug: 'api/evidence-and-exports' },
    ],
  },
  {
    label: 'Rust library',
    collapsed: true,
    items: [{ label: 'Embedding', slug: 'rust/embedding' }],
  },
  {
    label: 'Build with AI',
    collapsed: true,
    items: [
      { label: 'AI workflows', slug: 'ai' },
      { label: 'AI-friendly documentation', slug: 'ai/ai-friendly-documentation' },
      { label: 'Agent skills', slug: 'ai/agent-skills' },
      { label: 'Connect with MCP', slug: 'ai/mcp' },
      { label: 'Review reports', slug: 'ai/review-reports' },
    ],
  },
  {
    label: 'Resources',
    collapsed: true,
    items: [
      { label: 'Best practices', slug: 'resources/best-practices' },
      { label: 'FAQ', slug: 'resources/faq' },
      { label: 'Glossary', slug: 'resources/glossary' },
      { label: 'Troubleshooting', slug: 'resources/troubleshooting' },
    ],
  },
  {
    label: 'Contribute',
    collapsed: true,
    items: [
      { label: 'Development', slug: 'contribute/development' },
      { label: 'Support Sonjoo', slug: 'contribute/support' },
      { label: 'Rule validation', slug: 'contribute/rule-validation' },
      { label: 'Crawl benchmark', slug: 'contribute/crawl-benchmark' },
      { label: 'Page inventory benchmark', slug: 'contribute/inventory-benchmark' },
    ],
  },
  {
    label: 'Features',
    collapsed: true,
    items: [
      { label: 'Feature overview', slug: 'features' },
      { label: 'Log File Analyser', slug: 'features/log-import' },
      { label: 'Crawler activity in logs', slug: 'features/log-activity' },
      { label: 'Website crawling', slug: 'features/crawling' },
      { label: 'Technical SEO', slug: 'features/technical-seo' },
      { label: 'Content, links and schema', slug: 'features/content-links-schema' },
      { label: 'Accessibility, performance and rendering', slug: 'features/accessibility-performance-rendering' },
      { label: 'AI search and custom extraction', slug: 'features/ai-search-extraction' },
      { label: 'Dashboard, scoring and reports', slug: 'features/dashboard-reports' },
      { label: 'History, comparison and scheduling', slug: 'features/history-scheduling' },
      { label: 'HTTP API features', slug: 'features/http-api' },
      { label: 'MCP and agent skills', slug: 'features/mcp-agent-skills' },
      { label: 'Automation and Rust integration', slug: 'features/automation-extensibility' },
      { label: 'Privacy and local data', slug: 'features/privacy-installation' },
      { label: 'Audit rule catalog', slug: 'features/rules' },
      {
        label: 'Rule categories',
        collapsed: true,
        items: ruleCategories.map(({ name, slug }) => ({ label: name, slug })),
      },
    ],
  },
];

export function pageItems(items) {
  return items.flatMap((item) => item.items ? pageItems(item.items) : [item]);
}

export const slugs = pageItems(sidebar).map(({ slug }) => slug);

export function sectionFor(slug) {
  return sidebar.find(({ items }) => pageItems(items).some((item) => item.slug === slug));
}

export function trailFor(slug) {
  const section = sectionFor(slug);
  if (!slug || !section) return [];
  const items = pageItems(section.items);
  const first = items[0];
  const current = items.find((item) => item.slug === slug);
  if (!current) return [];
  return [
    { label: 'Docs', slug: '' },
    ...(first.slug && first !== current ? [{ label: section.label, slug: first.slug }] : []),
    first === current ? { label: section.label, slug } : current,
  ];
}

export function pageUrl(slug = '') {
  return new URL(slug ? base + '/' + slug + '/' : base + '/', site);
}

export function markdownPath(slug = '') {
  return base + '/' + (slug || 'index') + '.md';
}
