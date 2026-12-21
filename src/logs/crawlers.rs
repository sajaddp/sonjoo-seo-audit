//! Re-evaluate product claims on saved User-Agents. Claims grant no network trust.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Product {
    name: String,
    #[serde(default)]
    groups: Vec<String>,
    #[serde(default)]
    disabled: bool,
    #[serde(
        default,
        rename = "referralHost",
        skip_serializing_if = "Option::is_none"
    )]
    referral_host: Option<String>,
}

#[derive(Default)]
pub(super) struct Catalog {
    custom: Vec<Product>,
    groups: BTreeMap<String, BTreeSet<String>>,
}

const BUILTINS: &[(&str, &str)] = &[
    ("Googlebot", "search"),
    ("Googlebot-Image", "search"),
    ("Googlebot-Video", "search"),
    ("Googlebot-News", "search"),
    ("bingbot", "search"),
    ("GoogleOther", "retrieval"),
    ("Google-CloudVertexBot", "retrieval"),
    ("GPTBot", "training"),
    ("OAI-SearchBot", "search"),
    ("ChatGPT-User", "retrieval"),
    ("ClaudeBot", "training"),
    ("Claude-SearchBot", "search"),
    ("Claude-User", "retrieval"),
    ("PerplexityBot", "search"),
    ("Perplexity-User", "retrieval"),
    ("DuckDuckBot", "search"),
    ("Applebot", "search"),
    ("YandexBot", "search"),
    ("Baiduspider", "search"),
    ("Amazonbot", "search"),
    ("CCBot", "training"),
    ("Bytespider", "training"),
    ("meta-externalagent", "training"),
    ("MistralAI-User", "retrieval"),
];

fn products(agent: &str) -> impl Iterator<Item = &str> {
    agent
        .split_ascii_whitespace()
        .map(|s| {
            s.split_once("://").map_or(s, |(prefix, _)| {
                prefix
                    .rsplit_once(['(', ';', ','])
                    .map_or("", |(before, _)| before)
            })
        })
        .flat_map(|s| s.split(['(', ')', ';', ',']))
        .filter_map(|s| s.split('/').next())
        .filter(|s| !s.is_empty())
}

fn valid_product(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

pub(super) fn candidates(agent: &str) -> Vec<&str> {
    products(agent)
        .filter(|s| valid_product(s))
        .take(8)
        .collect()
}

pub(super) fn device(agent: &str) -> &'static str {
    let has = |word: &str| products(agent).any(|s| s.eq_ignore_ascii_case(word));
    let mobile = has("Mobile") && has("Android");
    let desktop = (has("X11") && has("Linux") && has("x86_64"))
        || (!has("Mobile")
            && !has("Android")
            && has("AppleWebKit")
            && has("KHTML")
            && has("compatible")
            && has("Chrome")
            && has("Safari"));
    match (mobile, desktop) {
        (true, false) => "Smartphone",
        (false, true) if !has("Android") && !has("Mobile") => "Desktop",
        _ => "Unknown",
    }
}

// Keep only the reviewed domain, never arbitrary subdomains, paths or query strings.
const PROVIDERS: &[(&str, &[&str], &[&str])] = &[
    (
        "ChatGPT",
        &["chatgpt.com", "chat.openai.com"],
        &["GPTBot", "OAI-SearchBot", "ChatGPT-User"],
    ),
    (
        "Perplexity",
        &["perplexity.ai"],
        &["PerplexityBot", "Perplexity-User"],
    ),
    (
        "Gemini",
        &["gemini.google.com"],
        &["GoogleOther", "Google-CloudVertexBot"],
    ),
    (
        "Claude",
        &["claude.ai"],
        &["ClaudeBot", "Claude-SearchBot", "Claude-User"],
    ),
    ("Mistral", &["chat.mistral.ai"], &["MistralAI-User"]),
    ("Copilot", &["copilot.microsoft.com"], &["bingbot"]),
];

impl Catalog {
    fn hosts(&self) -> impl Iterator<Item = (&str, &str)> {
        PROVIDERS
            .iter()
            .flat_map(|(name, hosts, _)| hosts.iter().map(|h| (*h, *name)))
            .chain(
                self.custom
                    .iter()
                    .filter(|p| !p.disabled)
                    .filter_map(|p| Some((p.referral_host.as_deref()?, p.name.as_str()))),
            )
    }
    pub fn provider(&self, host: &str) -> Option<&str> {
        self.hosts().find_map(|(h, p)| (host == h).then_some(p))
    }
    pub fn crawler_provider<'a>(&'a self, bot: &'a str) -> Option<&'a str> {
        PROVIDERS
            .iter()
            .find_map(|(name, _, bots)| bots.contains(&bot).then_some(*name))
            .or_else(|| {
                self.custom
                    .iter()
                    .find(|p| p.name == bot && !p.disabled && p.referral_host.is_some())
                    .map(|p| p.name.as_str())
            })
    }
    pub fn referral(&self, value: &str) -> &str {
        if matches!(value, "" | "-") {
            return "missing";
        }
        let Some((scheme, rest)) = value.split_once("://") else {
            return "ambiguous";
        };
        if !matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http")
            || rest.starts_with('/')
            || value.contains('\\')
            || value.split(',').skip(1).any(|s| s.contains("://"))
            || value.contains(char::is_whitespace)
        {
            return "ambiguous";
        }
        let Ok(url) = url::Url::parse(value) else {
            return "ambiguous";
        };
        let Some(host) = url.domain() else {
            return "other";
        };
        let host = host.strip_suffix('.').unwrap_or(host);
        if host
            .split('.')
            .any(|label| label.is_empty() || label.starts_with('-') || label.ends_with('-'))
        {
            return "ambiguous";
        }
        let mut matches = self
            .hosts()
            .filter(|(h, _)| host == *h || host.strip_suffix(h).is_some_and(|s| s.ends_with('.')));
        match (matches.next(), matches.next()) {
            (Some((domain, _)), None) => domain,
            (None, _) => "other",
            _ => "ambiguous",
        }
    }

    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join("crawlers.json");
        let custom: Vec<Product> = match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            _ => {
                let file = regular_file(&path)?;
                ensure!(
                    file.metadata()?.len() <= MAX_LINE as u64,
                    "Oversized crawlers.json"
                );
                serde_json::from_reader(file.take(MAX_LINE as u64))
                    .context("Invalid crawlers.json")?
            }
        };
        ensure!(custom.len() <= 128, "Too many custom crawlers");
        let mut catalog = Self {
            custom,
            ..Self::default()
        };
        let mut names = BTreeSet::from(["unknown".into(), "ambiguous".into()]);
        for &(name, group) in BUILTINS {
            names.insert(name.to_ascii_lowercase());
            catalog
                .groups
                .entry(group.into())
                .or_default()
                .insert(name.into());
        }
        for item in &catalog.custom {
            ensure!(
                valid_product(&item.name) && names.insert(item.name.to_ascii_lowercase()),
                "Invalid or duplicate crawler name"
            );
            ensure!(
                item.groups.len() <= 8 && item.groups.iter().all(|g| valid_name(g)),
                "Use up to eight lowercase groups per crawler"
            );
            if let Some(host) = &item.referral_host {
                ensure!(
                    !PROVIDERS
                        .iter()
                        .any(|(name, _, _)| name.eq_ignore_ascii_case(&item.name))
                        && host.len() <= 253
                        && host.contains('.')
                        && host.split('.').all(|label| (1..=63).contains(&label.len())
                            && !label.starts_with('-')
                            && !label.ends_with('-')
                            && label.bytes().all(|b| b.is_ascii_lowercase()
                                || b.is_ascii_digit()
                                || b == b'-')),
                    "Use a lowercase referral hostname"
                );
            }
            if !item.disabled {
                for group in &item.groups {
                    catalog
                        .groups
                        .entry(group.clone())
                        .or_default()
                        .insert(item.name.clone());
                }
            }
        }
        Ok(catalog)
    }
    pub fn lookup(&self, name: &str) -> Option<&str> {
        BUILTINS
            .iter()
            .map(|(n, _)| *n)
            .chain(
                self.custom
                    .iter()
                    .filter(|p| !p.disabled)
                    .map(|p| p.name.as_str()),
            )
            .find(|n| n.eq_ignore_ascii_case(name))
    }
    pub fn identify(&self, agent: &str) -> &str {
        let mut claim = None;
        for token in products(agent) {
            if let Some(bot) = self.lookup(token) {
                if claim.is_some_and(|previous| previous != bot) {
                    return "Ambiguous";
                }
                claim = Some(bot);
            }
        }
        claim.unwrap_or("Unknown")
    }

    pub fn select(&self, filter: Option<&str>, bots_only: bool) -> Result<Selection> {
        let mut selected = BTreeSet::new();
        if let Some(spec) = filter {
            ensure!(spec.len() <= 1024, "Too many crawler filters");
            for name in spec.split(',').map(str::trim) {
                if let Some(group) = name.strip_prefix('@') {
                    selected.extend(
                        self.groups
                            .get(group)
                            .context("Unknown crawler group")?
                            .iter()
                            .cloned(),
                    );
                } else {
                    let product=self.lookup(name).or_else(||["Unknown","Ambiguous"].into_iter().find(|p| !bots_only && p.eq_ignore_ascii_case(name)))
                        .context("Choose a crawler name or @group. Unknown and Ambiguous require all traffic.")?;
                    selected.insert(product.to_owned());
                }
            }
        }
        Ok(Selection {
            selected,
            bots_only,
        })
    }
    pub fn summary(&self) -> Value {
        json!({"builtins":1,"custom":self.custom})
    }
}

pub(super) struct Selection {
    selected: BTreeSet<String>,
    bots_only: bool,
}

impl Selection {
    pub fn matches(&self, bot: &str) -> bool {
        (!self.bots_only || !matches!(bot, "Unknown" | "Ambiguous"))
            && (self.selected.is_empty() || self.selected.contains(bot))
    }
    pub fn names(&self) -> Option<String> {
        (!self.selected.is_empty())
            .then(|| self.selected.iter().cloned().collect::<Vec<_>>().join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_claims_and_device_evidence() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("crawlers.json");
        fs::write(
            &path,
            r#"[{"name":"LocalBot","groups":["search","training"]},{"name":"Off","disabled":true}]"#,
        )?;
        let c = Catalog::load(dir.path())?;
        assert_eq!(c.referral("https://chatgpt.com/a,b"), "chatgpt.com");
        assert_eq!(c.referral("https://.chatgpt.com/"), "ambiguous");
        let filter = c.select(Some("LocalBot,@search,@training"), false)?;
        assert!(filter.matches(c.identify("localbot/1.0")));
        assert_eq!(c.identify("LocalBot;Googlebot"), "Ambiguous");
        assert_eq!(
            c.identify("Off/2.0 (+https://example.org/a;LocalBot)"),
            "Unknown"
        );
        assert_eq!(device("Googlebot/2.1 Mobile"), "Unknown");
        assert_eq!(device("Android Mobile Googlebot/2.1"), "Smartphone");
        assert_eq!(device("(X11; Linux x86_64) Googlebot/2.1"), "Desktop");
        assert_eq!(device("Mobile Android (X11; Linux x86_64)"), "Unknown");
        fs::write(path, r#"[{"name":"googlebot"}]"#)?;
        assert!(Catalog::load(dir.path()).is_err());
        Ok(())
    }
}
