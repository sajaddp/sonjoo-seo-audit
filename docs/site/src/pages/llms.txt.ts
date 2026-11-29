import type { APIRoute } from 'astro';
import { base, markdownPath, pageItems, pageUrl, sidebar, site } from '../../site.config.mjs';
import { publishedDocs } from '../lib/docs';

const optionalGroups = new Set(['Contribute', 'Resources']);

export const GET: APIRoute = async () => {
  const docs = new Map((await publishedDocs()).map(({ slug, entry }) => [slug, entry.data]));
  const lines = [
    '# Sonjoo documentation',
    '',
    '> Sonjoo runs technical SEO audits and crawls locally and reports rule IDs, affected URLs, coverage, and evidence.',
    '',
    'Use these Markdown pages for examples and contract details. The [heading map](' +
      new URL(base + '/docs_map.md', site).href + ') links to specific topics in the ' +
      '[HTML documentation](' + pageUrl().href + ').',
    '',
  ];

  for (const group of sidebar.filter(({ label }) => !optionalGroups.has(label))) {
    lines.push('## ' + group.label, '');
    for (const { slug } of pageItems(group.items)) addLink(slug);
    lines.push('');
  }
  lines.push('## Optional', '');
  for (const group of sidebar.filter(({ label }) => optionalGroups.has(label))) {
    for (const { slug } of pageItems(group.items)) addLink(slug);
  }

  function addLink(slug: string) {
    const data = docs.get(slug);
    if (!data) throw new Error('Missing indexed page: ' + slug);
    lines.push('- [' + data.title + '](' + new URL(markdownPath(slug), site).href + '): ' + data.description);
  }

  return new Response(lines.join('\n') + '\n', {
    headers: { 'Content-Type': 'text/plain; charset=utf-8' },
  });
};
