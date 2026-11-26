# Sonjoo — Free SEO Audit

Sonjoo crawls your website, shows which pages are affected, and explains what to fix. It checks technical SEO and signals that matter for answer engines (AEO) and generative search (GEO), including indexability, structured data, and access for AI crawlers.

## Run the dashboard

Install Rust and a C compiler, then run this command from the repository. [Install Rust](https://rustup.rs/)

```sh
cargo run --locked -- serve --port 7360 --no-open
```

Open the dashboard, enter a website URL, and select **Run audit**. Sonjoo follows links on the site up to the page limit. Turn off **Crawl linked pages** to check a single URL. [Open the local dashboard](http://127.0.0.1:7360/)

Enable **Render with Chromium** when you want to inspect JavaScript-rendered content and collect browser measurements. Press Ctrl+C in the terminal to stop the dashboard.

## Read and export reports

- Search findings or filter by category and status. Open a finding to see affected pages, evidence, and suggested fixes.
- Open **Reports** to revisit saved audits. You can also save a temporary report from its summary.
- Use **Export report** to download offline HTML, Markdown, JSON, or a text report for AI assistants.

## Run from the terminal

```sh
cargo install --locked --path .
sonjoo audit https://example.com --crawl --max-pages 10 --format html --output audit.html
```

Use `sonjoo init --yes` to create a `sonjoo.toml` file for project settings such as crawl limits and rule overrides.

## Run the tests

```sh
cargo test --locked --all-targets
```

[Development checks](docs/DEVELOPMENT.md)

## License and support

Personal projects and independent freelance projects taken on by individuals
in their own name are free. Companies and other businesses pay
**5 to 100 USDT per project**, with one payment covering repeat audits for that project.
There is no need to send a transaction hash. Anyone can donate any amount to
support development. Both payments go to the same wallet on Ethereum Mainnet (ERC-20).

[Pay or donate in USDT](SUPPORT.md) · [Sonjoo Use License](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)

[Created by Sajad Dehshiri](https://sajaddehshiri.ir/)
