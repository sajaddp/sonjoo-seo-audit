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
      social: [{ icon: 'github', label: 'Sonjoo on GitHub', href: repo }],
      sidebar,
      components: {
        Head: './src/components/Head.astro',
        PageTitle: './src/components/PageTitle.astro',
      },
      customCss: ['./src/styles/theme.css'],
    }),
    sitemap({ filter: (page) => canonicalPages.has(page) }),
  ],
});
