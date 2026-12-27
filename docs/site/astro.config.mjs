import { satteri } from '@astrojs/markdown-satteri';
import { compactCode, qrImages, tableAccessibility } from './scripts/markdown.mjs';
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import sitemap from '@astrojs/sitemap';
import { base, pageUrl, repo, sidebar, site, slugs } from './site.config.mjs';

const canonicalPages = new Set(slugs.map((slug) => pageUrl(slug).href));

export default defineConfig({
  site,
  base,
  output: 'static',
  redirects: { '/features/cli-configuration': pageUrl('cli/configuration').pathname },
  markdown: { processor: satteri({ hastPlugins: [tableAccessibility, qrImages] }) },
  trailingSlash: 'always',
  integrations: [
    starlight({
      title: 'Sonjoo Docs',
      description: 'Learn to audit sites with Sonjoo and automate technical SEO with the CLI, local API and agent tools.',
      favicon: '/favicon.png',
      disable404Route: true,
      expressiveCode: {
        plugins: [compactCode],
        minSyntaxHighlightingColorContrast: 7.25,
        styleOverrides: {
          // Match the dashboard's soft surface so syntax contrast is computed at build time.
          codeBackground: ({ theme }) => theme.type === 'dark' ? '#1c2d45' : '#f5f8fc',
        },
      },
      social: [{ icon: 'github', label: 'Sonjoo on GitHub', href: repo }],
      sidebar,
      components: {
        SiteTitle: './src/components/SiteTitle.astro',
        TwoColumnContent: './src/components/TwoColumnContent.astro',
        Head: './src/components/Head.astro',
        Header: './src/components/Header.astro',
        MarkdownContent: './src/components/MarkdownContent.astro',
        PageTitle: './src/components/PageTitle.astro',
        Pagination: './src/components/Pagination.astro',
        Search: './src/components/Search.astro',
      },
      customCss: ['./src/styles/theme.css'],
    }),
    sitemap({ filter: (page) => canonicalPages.has(page) }),
  ],
});
