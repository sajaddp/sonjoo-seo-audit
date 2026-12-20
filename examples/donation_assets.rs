//! Generate address-only QR codes locally, without shipping an encoder in Sonjoo.
use qrcode::{QrCode, render::svg};
use sonjoo::donation::NETWORKS;
use std::fmt::Write as _;
use std::fs;

fn assets() -> Vec<(String, String)> {
    const MARKER: &str = "<!-- Generated with cargo run --example donation_assets -->";
    let mut files = Vec::new();
    let mut guide = include_str!("../SUPPORT.md")
        .split_once(MARKER)
        .expect("SUPPORT.md marker")
        .0
        .to_owned();
    writeln!(guide, "{MARKER}").unwrap();
    for network in NETWORKS {
        let path = format!(
            "docs/site/public/donations/{}.svg",
            network.name.to_ascii_lowercase()
        );
        let qr = QrCode::new(network.recipient)
            .expect("valid address length")
            .render::<svg::Color>()
            .module_dimensions(4, 4)
            .build();
        writeln!(guide, "\n## {} Mainnet\n\n**{}** · Network fee in **{}**\n\nRecipient wallet\n\n```text\n{}\n```\n\n![{} recipient QR]({path})",
            network.name, network.assets, network.fee, network.recipient, network.name).unwrap();
        files.push((path, qr));
    }
    files.push(("SUPPORT.md".into(), guide));
    files
}

fn main() -> std::io::Result<()> {
    for (path, content) in assets() {
        fs::write(path, content)?;
    }
    Ok(())
}

#[test]
fn donation_qrs_and_guide_match_the_recipient_wallets() {
    for (path, content) in assets() {
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            content,
            "Regenerate {path} with cargo run --example donation_assets"
        );
    }
}
