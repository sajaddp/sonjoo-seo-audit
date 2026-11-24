# SEO Audit with Rust

Run a local dashboard to check a website and view its SEO report.

## Run the dashboard

Install [Rust](https://rustup.rs/) and a C compiler. From this repository, run:

```sh
cargo run --locked -- serve --port 7360 --no-open
```

Open [http://127.0.0.1:7360](http://127.0.0.1:7360). Click **New audit**, enter a URL such as `https://example.com`, and click **Run audit**. When it finishes, review the findings or use **Export** to download the report. Press Ctrl+C in the terminal to stop the dashboard.

The dashboard is built into the Rust program. Chromium is optional for browser measurements.

## Run the tests

```sh
cargo test --locked
```

[Development checks](docs/DEVELOPMENT.md) · [MIT license](LICENSE)
