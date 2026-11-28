export const site = 'https://sajaddp.github.io';
export const base = '/sonjoo-seo-audit';
export const repo = 'https://github.com/sajaddp/sonjoo-seo-audit';

export const sidebar = [
  {
    label: 'Get started',
    items: [
      { label: 'Introduction', slug: '' },
      'start/install',
      'start/first-audit',
    ],
  },
  {
    label: 'Guides',
    collapsed: true,
    items: ['guides/audit-and-crawl', 'guides/reports-and-coverage', 'guides/ci-gates'],
  },
  {
    label: 'CLI',
    collapsed: true,
    items: ['cli/commands', 'cli/configuration', 'cli/exports', 'cli/exit-codes'],
  },
  {
    label: 'Local HTTP API',
    collapsed: true,
    items: ['api/quickstart', 'api/authentication', 'api/runs-and-findings', 'api/reference'],
  },
  {
    label: 'Rust library',
    collapsed: true,
    items: ['rust/embedding'],
  },
  {
    label: 'Build with AI',
    items: [
      { label: 'Build with AI', slug: 'ai' },
      'ai/ai-friendly-documentation',
      'ai/agent-skills',
      'ai/mcp',
      'ai/review-reports',
    ],
  },
  {
    label: 'Resources',
    items: ['resources/best-practices', 'resources/faq', 'resources/glossary', 'resources/troubleshooting'],
  },
  {
    label: 'Contribute',
    collapsed: true,
    items: ['contribute/development', 'contribute/rule-validation', 'contribute/crawl-benchmark'],
  },
];

export const slugs = sidebar.flatMap(({ items }) =>
  items.map((item) => typeof item === 'string' ? item : item.slug)
);

export function pageUrl(slug = '') {
  return new URL(slug ? base + '/' + slug + '/' : base + '/', site);
}

export function markdownPath(slug = '') {
  return base + '/' + (slug || 'index') + '.md';
}
