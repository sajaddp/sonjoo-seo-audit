import { getCollection } from 'astro:content';
import { unified } from 'unified';
import remarkParse from 'remark-parse';
import remarkGfm from 'remark-gfm';
import remarkStringify from 'remark-stringify';
import { visit } from 'unist-util-visit';
import { pageUrl, slugs } from '../../site.config.mjs';
import { homeMarkdown } from './home';

const markdown = unified().use(remarkParse).use(remarkGfm).use(remarkStringify);

export async function publishedDocs() {
  const entries = await getCollection('docs', ({ data }) => !data.draft);
  const bySlug = new Map(entries.map((entry) => [
    entry.id.replace(/(?:^|\/)index$/, ''),
    entry,
  ]));

  for (const slug of bySlug.keys()) {
    if (!slugs.includes(slug)) throw new Error('Published page missing from sidebar: ' + slug);
  }
  return slugs.map((slug) => {
    const entry = bySlug.get(slug);
    if (!entry) throw new Error('Sidebar points to a missing page: ' + slug);
    return { slug, entry };
  });
}

export function documentMarkdown(
  { slug, entry }: Awaited<ReturnType<typeof publishedDocs>>[number],
) {
  const canonical = pageUrl(slug);
  const tree = markdown.parse(entry.body ?? '');

  visit(tree, ['link', 'image', 'definition'], (node) => {
    if ('url' in node) node.url = new URL(node.url, canonical).href;
  });

  const home = slug === '' ? homeMarkdown() : undefined;
  return [
    '# ' + entry.data.title,
    '> ' + entry.data.description,
    'Canonical documentation: <' + canonical.href + '>',
    home?.introduction,
    markdown.stringify(tree).replace(/^<!-- docs-test:.* -->\s*$/gm, '').trim(),
    home?.closing,
  ].filter(Boolean).join('\n\n') + '\n';
}

export function markdownResponse(content: string) {
  return new Response(content, {
    headers: { 'Content-Type': 'text/markdown; charset=utf-8' },
  });
}
