import type { APIRoute } from 'astro';
import { render } from 'astro:content';
import { markdownPath, pageUrl, site } from '../../site.config.mjs';
import { markdownResponse, publishedDocs } from '../lib/docs';
import { homeSections } from '../lib/home';

export const GET: APIRoute = async () => {
  const sections = await Promise.all((await publishedDocs()).map(async ({ slug, entry }) => {
    const { headings } = await render(entry);
    const canonical = pageUrl(slug);
    const lines = [
      '## [' + entry.data.title + '](' + canonical.href + ')',
      '',
      '[Markdown](' + new URL(markdownPath(slug), site).href + ')',
      '',
    ];
    const renderedHeadings = headings.filter(({ depth }) => depth === 2 || depth === 3);
    const homeHeading = ({ id, title }: { id: string; title: string }) => ({ depth: 2, slug: id, text: title });
    const outline = slug ? renderedHeadings : [
      ...[homeSections.download, homeSections.report, homeSections.comparison].map(homeHeading),
      { ...homeHeading(homeSections.recommendations), depth: 3 },
      homeHeading(homeSections.benchmark),
      homeHeading(homeSections.capabilities),
      ...renderedHeadings,
      homeHeading(homeSections.support),
    ];
    for (const heading of outline) {
      const link = new URL(canonical);
      link.hash = heading.slug;
      const label = heading.text.replace(/[\\[\]]/g, '\\$&');
      lines.push((heading.depth === 3 ? '  ' : '') + '- [' + label + '](' + link.href + ')');
    }
    return lines.join('\n').trimEnd();
  }));
  return markdownResponse('# Sonjoo documentation map\n\n' + sections.join('\n\n') + '\n');
};
