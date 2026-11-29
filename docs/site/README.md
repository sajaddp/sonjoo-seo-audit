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

## Edit and verify

- Add public pages to the sidebar in `site.config.mjs`. The sidebar is
  also the inventory for the sitemap, Markdown downloads, `llms.txt` and
  `docs_map.md`. Keep stable slugs and use descriptive heading links.
- Edit the contributor development, rule validation and crawl benchmark
  guides in [the repository docs directory](../). The content preparation
  step imports those three files and updates their links for Pages.
- Use runnable snippets and real fixture evidence. Describe product and API
  capabilities with the version that was verified. Keep credentials and
  private reports out of examples and public content.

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

## Release after the repository is public

1. Confirm the GitHub repository is public and review the static build for
   public release. Check the site URL and base path against the planned Pages
   address.
2. Set the GitHub Pages source to **GitHub Actions**. When changes to the site,
   its imported contributor guides, or its shared assets reach `main`,
   **Publish documentation to GitHub Pages** builds with Node.js 24 and
   publishes only `docs/site/dist/`. To redeploy, run the same workflow
   manually on `main` from the Actions tab.
3. Wait for the deployment and public URL checks to pass. To repeat the checks
   from the repository root after installing the site dependencies, run
   `node docs/site/scripts/verify-pages.mjs`. Review crawler policy at the
   origin root, where `robots.txt` takes effect.
4. Verify the site in Google Search Console, submit `sitemap-index.xml`,
   inspect representative URLs, and record baselines for index coverage
   and generative search impressions once data is available.

[GitHub Pages publishing guide](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site) · [Astro Pages deployment guide](https://docs.astro.build/en/guides/deploy/github/)

The site uses Sonjoo's existing logo and local font assets. The build includes
the [font licenses](../../ui/fonts/) as `font-licenses.txt`.
