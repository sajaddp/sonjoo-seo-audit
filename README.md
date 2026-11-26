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

Eligible individual use, including independent commercial work, is free.
Internal company use requires a one-time payment of 5 to 100 USDT per
legal entity on Ethereum Mainnet.

[Sonjoo Use License](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md) · [Support and transfer details](SUPPORT.md)

[Created by Sajad Dehshiri](https://sajaddehshiri.ir/)
