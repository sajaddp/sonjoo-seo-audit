//! Transfer details for voluntary donations to Sonjoo.

pub const RECIPIENT: &str = "0xe933564191F41129993582d52E932b4d14FD60E1";
pub const BITCOIN_RECIPIENT: &str = "bc1q3c5zzarjthpd48zplnn552eaykflepjgfw90eg";
pub const USDT_CONTRACT: &str = "0xdAC17F958D2ee523a2206206994597C13D831ec7";
pub const ETHEREUM_MAINNET_CHAIN_ID: &str = "1";
pub const SUGGESTED_USDT: &str = "5";

// Regenerate the address QRs and SUPPORT.md with cargo run --example donation_assets.
pub struct Network {
    pub name: &'static str,
    pub chain_id: Option<&'static str>,
    pub assets: &'static str,
    pub recipient: &'static str,
    pub fee: &'static str,
    pub tokens: &'static [(&'static str, &'static str)],
}

pub const NETWORKS: &[Network] = &[
    Network {
        name: "Ethereum",
        chain_id: Some(ETHEREUM_MAINNET_CHAIN_ID),
        assets: "USDT (ERC-20)",
        recipient: RECIPIENT,
        fee: "ETH",
        tokens: &[("USDT contract", USDT_CONTRACT)],
    },
    Network {
        name: "Bitcoin",
        chain_id: None,
        assets: "BTC",
        recipient: BITCOIN_RECIPIENT,
        fee: "BTC",
        tokens: &[],
    },
    Network {
        name: "Solana",
        chain_id: None,
        assets: "SOL · USDT (SPL) · USDC (native)",
        recipient: "88jc7TpCRBx4ZexHfx97xFmFF41ZD313uow9Gyh2vSwd",
        fee: "SOL",
        tokens: &[
            // https://tether.to/en/supported-protocols/
            ("USDT mint", "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB"),
            // https://developers.circle.com/stablecoins/usdc-contract-addresses
            ("USDC mint", "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"),
        ],
    },
];

pub(crate) fn page() -> String {
    let mut wallets = String::new();
    for network in NETWORKS {
        let mut verification = String::new();
        if !network.tokens.is_empty() {
            verification.push_str("<details><summary>Verify token details</summary><p>For identification only. Never send funds to these addresses.</p>");
            for (label, address) in network.tokens {
                verification.push_str(&format!("<p>{label}<code dir=\"ltr\">{address}</code></p>"));
            }
            verification.push_str("</details>");
        }
        wallets.push_str(
            &include_str!("../ui/workbench/wallet.html")
                .replace("{{id}}", &network.name.to_ascii_lowercase())
                .replace("{{name}}", network.name)
                .replace("{{assets}}", network.assets)
                .replace("{{address}}", network.recipient)
                .replace("{{fee}}", network.fee)
                .replace("{{verification}}", &verification),
        );
    }
    include_str!("../ui/workbench/donate.html").replace("{{wallets}}", &wallets)
}
