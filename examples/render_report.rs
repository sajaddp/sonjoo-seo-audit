//! Development-only renderer parity adapter; no audit or network requests.
use anyhow::{bail, Context, Result};
use std::io::Write;
fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if !(3..=4).contains(&args.len()) {
        bail!("Usage: cargo run --example render_report -- INPUT.json FORMAT");
    }
    let input = std::fs::read_to_string(&args[1]).context("Read input audit JSON")?;
    let result: serde_json::Value =
        serde_json::from_str(&input).context("Parse input audit JSON")?;
    let text = if args.get(3).map(String::as_str) == Some("live") {
        seo_audit_with_rust::reports::render_live(&result, &args[2])?
    } else {
        seo_audit_with_rust::reports::render(&result, &args[2])?
    };
    std::io::stdout().write_all(text.as_bytes())?;
    Ok(())
}
