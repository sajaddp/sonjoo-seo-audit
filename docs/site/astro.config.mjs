import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import sitemap from '@astrojs/sitemap';
import { base, pageUrl, repo, sidebar, site, slugs } from './site.config.mjs';

const canonicalPages = new Set(slugs.map((slug) => pageUrl(slug).href));

export default defineConfig({
  site,
  base,
  output: 'static',
  trailingSlash: 'always',
  integrations: [
    starlight({
      title: 'Sonjoo Docs',
      description: 'Learn to audit sites with Sonjoo and automate technical SEO with the CLI, local API and agent tools.',
      logo: { src: '../../ui/images/sonjoo-mark.png', alt: '' },
      favicon: '/favicon.png',
      disable404Route: true,
      expressiveCode: {
        minSyntaxHighlightingColorContrast: 7.25,
        styleOverrides: {
          // Match the dashboard's soft surface so syntax contrast is computed at build time.
          codeBackground: ({ theme }) => theme.type === 'dark' ? '#202f43' : '#edf2f7',
        },
      },
      social: [{ icon: 'github', label: 'Sonjoo on GitHub', href: repo }],
      sidebar,
      components: {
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
