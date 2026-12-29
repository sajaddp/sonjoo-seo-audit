# Sonjoo documentation site

The site uses Astro Starlight and serves static files under
`/sonjoo-seo-audit/` on the custom domain inherited from the account's GitHub
Pages site. The English guides, CLI and API references, and AI resources live
in `src/content/docs/`.

## Run locally

Use Node.js 24 or later. From the repository root:

```sh
npm ci --prefix docs/site
npm run build --prefix docs/site
npm run preview --prefix docs/site -- --host 127.0.0.1
```

Open [http://127.0.0.1:4321/sonjoo-seo-audit/](http://127.0.0.1:4321/sonjoo-seo-audit/).
Use `npm run dev --prefix docs/site` for editing. Use a fresh build and
preview to check Pagefind search, the sitemap and the static output.
After changing Markdown or Expressive Code plugins, run
`npm run build --prefix docs/site -- --force` to reprocess cached pages.
Press Ctrl+C in the preview terminal to stop it.

## Maintain the homepage

The product homepage uses the Starlight splash shell. Product components and
its route-specific stylesheet live in `src/components/home/` and
`src/styles/product-home.css`. The reference links live in
`src/content/docs/index.md`. Shared homepage facts are also used in the
Markdown export and documentation map.

The download panel and Markdown links use `src/lib/release.json`, a snapshot
of published GitHub assets for offline builds. The Pages workflow refreshes
it before building and runs again after a successful tagged release. Only
uploaded files with supported package names appear. To refresh the local
snapshot, run the release metadata step from `.github/workflows/pages.yml`
at the repository root with an authenticated GitHub CLI.

The sample report and fix queue read `../examples/crawl-report.json` at
build time. Use the reproduction steps beside that export when refreshing it.
The dashboard image comes from `../images/sonjoo-overview.webp`, and the social
JPEG is a 1200 × 630 capture of the homepage hero and its saved finding.

## Edit and verify

- Add public pages to the sidebar in `site.config.mjs`. The sidebar is
  also the inventory for the sitemap, Markdown downloads, `llms.txt` and
  `docs_map.md`. Keep stable slugs and use descriptive heading links.
- Edit the development, rule validation, crawl and page inventory benchmarks, audit methodology and scoring guides
  in [the repository docs directory](../). The content preparation step
  imports these sources and updates their links for Pages.
- Edit capability pages in `src/content/docs/features/`. The rule reference
  in its generated `rules/` directory combines the runtime IDs and categories
  in [the audit registry](../../assets/audit/) with behavior and evidence from
  [the rule validation contracts](../../tests/fixtures/rule_validation/). The
  docs build checks that every rule has exactly one contract in its category.
  Rule headings use their stable IDs so links can cite the exact check.
- Use runnable snippets and real fixture evidence. Describe product and API
  capabilities with the version that was verified. Keep credentials and
  private reports out of examples and public content.
- Keep each page within 1,500 HTML body elements. If a reference grows
  beyond that limit, move a self-contained task to a guide and link to its
  new section under the original heading. The site tests compare displayed
  code with the Markdown downloads and check links from earlier bookmarks.

```sh
npm exec --prefix docs/site -- playwright install --no-shell chromium
npm run test --prefix docs/site
cargo build --locked --bin sonjoo
python3 -B docs/site/examples/cli/verify.py
python3 -B docs/site/examples/api/verify.py
python3 -B docs/site/examples/ai/verify.py
```

Run the build before the site tests. The browser suite serves `dist/` on
loopback under the production path. Set `CHROMIUM_PATH` to use a local
Chromium or Chrome executable. The example verifiers run fenced
snippets from the Markdown against the repository's local fixture. Use
Python 3 for the verifiers, cURL for the API example, and jq for the API
and AEO shell examples. They use a temporary
`SONJOO_HOME` and read their token from a test server at runtime.

The MCP interoperability tests run the real Sonjoo process against the
local fixture with pinned TypeScript and Python SDKs. After building Sonjoo,
install the fixture's Node dependencies and use an active virtual
environment for the Python steps.

```sh
npm ci --prefix docs/site/examples/mcp --ignore-scripts
python -m pip install -r docs/site/examples/mcp/requirements.txt
python -B docs/site/examples/mcp/verify.py
```

The runner finds `target/debug/sonjoo` or `target/debug/sonjoo.exe`. Pass
`--sonjoo` with the path to a different executable to test it instead.

## Deploy and verify GitHub Pages

1. Review the static build and check the site URL and base path in
   `site.config.mjs` against the public Pages address.
2. Keep the GitHub Pages source set to **GitHub Actions**. **Publish
   documentation to GitHub Pages** deploys changes to site inputs on `main`.
   It builds with Node.js 24 and publishes only `docs/site/dist/`. To
   redeploy the current site, run the same workflow manually from `main`.
3. Wait for the deployment and public URL checks to pass. To repeat the checks
   from the repository root after installing the site dependencies, run
   `node docs/site/scripts/verify-pages.mjs`. Review crawler policy at the
   origin root, where `robots.txt` takes effect.
4. In Google Search Console, submit `sitemap-index.xml`, inspect representative
   URLs, and record index coverage or search performance when the property has
   data. The site build and URL checks verify publication and crawlable
   navigation. Search Console supplies separate evidence about indexing.

[GitHub Pages publishing guide](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site) · [Astro Pages deployment guide](https://docs.astro.build/en/guides/deploy/github/)

### Check the public domain after deployment

- Check that HTTP requests redirect to the matching HTTPS path. Review the
  HSTS lifetime with the host owner before extending it. Check the HTML response
  for `X-Content-Type-Options: nosniff` and an appropriate framing policy
  (`Content-Security-Policy: frame-ancestors` or `X-Frame-Options`). These
  settings belong to the host or CDN and cannot be set by this Pages build.
- The project sitemap is [sitemap-index.xml](https://sajaddehshiri.ir/sonjoo-seo-audit/sitemap-index.xml).
  Keep its URL in the domain's root `robots.txt` alongside the domain
  sitemap. Keep the documentation home in the project sitemap. If the
  domain sitemap also lists that page, the host owner can remove the
  duplicate there while preserving discovery of both sitemaps.
- Inspect the raw HTML of the agent skills guide. Pinned package names such
  as `skills@1.9.1` must stay intact in code examples. The template uses
  [Cloudflare's email obfuscation exclusions](https://developers.cloudflare.com/waf/tools/scrape-shield/email-address-obfuscation/)
  and the deployment check detects rewritten links inside code.

The site uses Sonjoo's logo and the bundled Vazirmatn variable font. The build includes
the [font license](../../ui/fonts/OFL-Vazirmatn.txt) as `font-licenses.txt`.
