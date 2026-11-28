export const site = 'https://sajaddp.github.io';
export const base = '/sonjoo-seo-audit';
export const repo = 'https://github.com/sajaddp/sonjoo-seo-audit';

export const sidebar = [
  {
    label: 'Get started',
    collapsed: true,
    items: [
      { label: 'Introduction', slug: '' },
      { label: 'Install Sonjoo', slug: 'start/install' },
      { label: 'First audit', slug: 'start/first-audit' },
    ],
  },
  {
    label: 'Guides',
    collapsed: true,
    items: [
      { label: 'Audit and crawl', slug: 'guides/audit-and-crawl' },
      { label: 'Reports and coverage', slug: 'guides/reports-and-coverage' },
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
      { label: 'Rule validation', slug: 'contribute/rule-validation' },
      { label: 'Crawl benchmark', slug: 'contribute/crawl-benchmark' },
    ],
  },
];

export const slugs = sidebar.flatMap(({ items }) => items.map(({ slug }) => slug));

export function sectionFor(slug) {
  return sidebar.find(({ items }) => items.some((item) => item.slug === slug));
}

export function trailFor(slug) {
  const section = sectionFor(slug);
  if (!slug || !section) return [];
  const first = section.items[0];
  const current = section.items.find((item) => item.slug === slug);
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
