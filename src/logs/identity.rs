//! A user agent claims a product. A range check concerns the address today,
//! never who controlled a historical request.
use super::*;
use ipnet::IpNet;
use std::{collections::BTreeMap, io::Write, net::IpAddr};

const GOOGLE: &str = "https://developers.google.com/static/crawling/ipranges/common-crawlers.json";
const BING: &str = "https://www.bing.com/toolbox/bingbot.json";
const GPT: &str = "https://openai.com/gptbot.json";
const SEARCH: &str = "https://openai.com/searchbot.json";
const CHAT: &str = "https://openai.com/chatgpt-user.json";
const TTL: i64 = 86400;
pub(super) const MAX_BYTES: u64 = 512 * 1024;

fn provider(bot: &str) -> Option<&'static str> {
    match bot {
        "Googlebot" | "Googlebot-Image" | "Googlebot-Video" | "Googlebot-News" => Some(GOOGLE),
        "bingbot" => Some(BING),
        "PerplexityBot" => Some("https://www.perplexity.ai/perplexitybot.json"),
        "GPTBot" => Some(GPT),
        "OAI-SearchBot" => Some(SEARCH),
        "ChatGPT-User" => Some(CHAT),
        _ => None,
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Identity {
    Verified,
    Contradicted,
    Unverified,
    Unknown,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Feed {
    creation_time: String,
    prefixes: Vec<Prefix>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Prefix {
    ipv4_prefix: Option<ipnet::Ipv4Net>,
    ipv6_prefix: Option<ipnet::Ipv6Net>,
}

#[derive(Deserialize, Serialize)]
struct Snapshot {
    source: String,
    published: String,
    fetched: i64,
    ranges: Vec<IpNet>,
}

impl Snapshot {
    fn parse(source: &str, body: &[u8], now: i64) -> Result<Self> {
        ensure!(body.len() as u64 <= MAX_BYTES, "Oversized range list");
        let feed: Feed = serde_json::from_slice(body)?;
        ensure!(
            (1..=4096).contains(&feed.prefixes.len())
                && (1..=64).contains(&feed.creation_time.len()),
            "Invalid range list"
        );
        let mut ranges = Vec::with_capacity(feed.prefixes.len());
        for p in feed.prefixes {
            let net = match (p.ipv4_prefix, p.ipv6_prefix) {
                (Some(v), None) => IpNet::V4(v),
                (None, Some(v)) => IpNet::V6(v),
                _ => bail!("Expected one CIDR per prefix"),
            };
            ensure!(net.prefix_len() > 0 && net == net.trunc(), "Invalid CIDR");
            ranges.push(net);
        }
        let mut ranges = IpNet::aggregate(&ranges);
        ranges.sort_unstable_by_key(IpNet::network);
        Ok(Self {
            source: source.into(),
            published: feed.creation_time,
            fetched: now,
            ranges,
        })
    }

    fn contains(&self, ip: IpAddr) -> bool {
        let i = self.ranges.partition_point(|net| net.network() <= ip);
        i > 0 && self.ranges[i - 1].contains(&ip)
    }
}

struct Evidence {
    snapshot: Option<Snapshot>,
    state: &'static str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    bot: Option<String>,
    asn: Option<u32>,
    #[serde(default)]
    cidrs: Vec<IpNet>,
    feed: Option<String>,
}

fn valid(net: &IpNet) -> bool {
    net.prefix_len() > 0 && *net == net.trunc()
}

fn rules(root: &Path) -> Result<Vec<Rule>> {
    let path = root.join("verification.json");
    if path
        .symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(vec![]);
    }
    let file = regular_file(&path)?;
    ensure!(
        file.metadata()?.len() <= MAX_LINE as u64,
        "Oversized verification.json"
    );
    let rules: Vec<Rule> =
        serde_json::from_reader(file.take(MAX_LINE as u64)).context("Invalid verification.json")?;
    ensure!(rules.len() <= 32, "Too many verification rules");
    let catalog = crawlers::Catalog::load(root)?;
    let mut keys = std::collections::BTreeSet::new();
    for rule in &rules {
        ensure!(
            rule.cidrs.len() <= 256
                && rule.cidrs.iter().all(valid)
                && rule.feed.is_some() == rule.cidrs.is_empty(),
            "Choose one feed or 1–256 canonical CIDRs"
        );
        if let Some(url) = &rule.feed {
            network::validate(url)?;
        }
        match (&rule.bot, rule.asn) {
            (Some(bot), None)
                if catalog.lookup(bot) == Some(bot.as_str())
                    && provider(bot).is_none()
                    && network::suffixes(bot).is_empty()
                    && keys.insert(bot.to_ascii_lowercase()) => {}
            (None, Some(asn))
                if asn > 0 && rule.feed.is_none() && keys.insert(format!("@{asn}")) => {}
            _ => bail!("Invalid, duplicate or reserved verification source"),
        }
    }
    Ok(rules)
}

// Cache a bounded number of DNS results for this process. No client addresses on disk.
type DnsCache = BTreeMap<(String, IpAddr), (i64, Identity)>;
static DNS: std::sync::Mutex<DnsCache> = std::sync::Mutex::new(BTreeMap::new());

pub(super) struct Checks<'a> {
    root: &'a Path,
    now: i64,
    online: bool,
    rules: Vec<Rule>,
    ownership: BTreeMap<u32, u64>,
    dns: DnsCache,
    dns_attempts: usize,
    dns_limited: bool,
    lookup: fn(&str, IpAddr) -> Result<bool>,
    feeds: BTreeMap<String, Evidence>,
    fetch: fn(&str) -> Result<Vec<u8>>,
}

impl<'a> Checks<'a> {
    pub fn new(root: &'a Path, online: bool) -> Result<Self> {
        Ok(Self {
            rules: rules(root)?,
            ownership: BTreeMap::new(),
            dns: BTreeMap::new(),
            dns_attempts: 0,
            dns_limited: false,
            lookup: network::dns,
            root,
            now: jiff::Timestamp::now().as_second(),
            online,
            feeds: BTreeMap::new(),
            fetch: network::download,
        })
    }

    fn confirm_dns(&mut self, bot: &str, ip: IpAddr) -> Identity {
        let key = (bot.to_owned(), ip);
        if let Some((_, state)) = self.dns.get(&key) {
            return *state;
        }
        let cached = DNS
            .lock()
            .unwrap()
            .get(&key)
            .copied()
            .filter(|(at, _)| (0..300).contains(&self.now.saturating_sub(*at)));
        let record = if let Some(pair) = cached {
            pair
        } else if !self.online {
            if self.dns.len() >= 256 {
                return Identity::Unknown;
            }
            (self.now, Identity::Unknown)
        } else if self.dns_attempts >= 8 {
            self.dns_limited = true;
            return Identity::Unknown;
        } else {
            self.dns_attempts += 1;
            let state = match (self.lookup)(bot, ip) {
                Ok(true) => Identity::Verified,
                Ok(false) => Identity::Contradicted,
                Err(_) => Identity::Unknown,
            };
            if state != Identity::Unknown {
                let mut cache = DNS.lock().unwrap();
                if cache.len() >= 256 {
                    cache.pop_first();
                }
                cache.insert(key.clone(), (self.now, state));
            }
            (self.now, state)
        };
        self.dns.insert(key, record);
        record.1
    }

    fn load(&self, source: &str) -> Evidence {
        let path = if self.rules.iter().any(|r| r.feed.as_deref() == Some(source)) {
            self.root.join(activity::token(&[], "feed", source))
        } else {
            self.root.join(source.rsplit('/').next().unwrap())
        };
        if let Some(snapshot) = regular_file(&path)
            .ok()
            .filter(|f| f.metadata().is_ok_and(|m| m.len() <= MAX_BYTES))
            .and_then(|f| serde_json::from_reader::<_, Snapshot>(f.take(MAX_BYTES)).ok())
            && snapshot.source == source
            && (0..TTL).contains(&self.now.saturating_sub(snapshot.fetched))
            && (1..=4096).contains(&snapshot.ranges.len())
            && (1..=64).contains(&snapshot.published.len())
            && snapshot.ranges.iter().all(valid)
            && snapshot.ranges.windows(2).all(|pair| {
                pair[0].network() < pair[1].network() && !pair[0].contains(&pair[1].network())
            })
        {
            return Evidence {
                snapshot: Some(snapshot),
                state: "cached",
            };
        }
        if !self.online {
            return Evidence {
                snapshot: None,
                state: "offline",
            };
        }
        let Ok(snapshot) =
            (self.fetch)(source).and_then(|data| Snapshot::parse(source, &data, self.now))
        else {
            return Evidence {
                snapshot: None,
                state: "unavailable",
            };
        };
        let save = || -> Result<()> {
            let mut tmp = tempfile::NamedTempFile::new_in(self.root)?;
            serde_json::to_writer(&mut tmp, &snapshot)?;
            tmp.flush()?;
            tmp.persist(path)?;
            Ok(())
        };
        let state = if save().is_ok() {
            "downloaded"
        } else {
            "cache-write-failed"
        };
        Evidence {
            snapshot: Some(snapshot),
            state,
        }
    }

    pub fn record_owner(&mut self, ip: Option<IpAddr>) {
        let Some(ip) = ip
            .map(|ip| ip.to_canonical())
            .filter(|ip| network::public(*ip))
        else {
            return;
        };
        for rule in &self.rules {
            if let Some(asn) = rule.asn
                && rule.cidrs.iter().any(|net| net.contains(&ip))
            {
                *self.ownership.entry(asn).or_default() += 1;
            }
        }
    }

    pub fn check(&mut self, bot: &str, ip: Option<IpAddr>) -> Identity {
        let Some(ip) = ip
            .map(|ip| ip.to_canonical())
            .filter(|ip| network::public(*ip))
        else {
            return Identity::Unknown;
        };
        let mut source = provider(bot);
        if matches!(bot, "Unknown" | "Ambiguous") {
            return Identity::Unknown;
        }
        if !network::suffixes(bot).is_empty() {
            return self.confirm_dns(bot, ip);
        }
        if let Some(rule) = self.rules.iter().find(|r| r.bot.as_deref() == Some(bot)) {
            if rule.feed.is_none() {
                return if rule.cidrs.iter().any(|net| net.contains(&ip)) {
                    Identity::Verified
                } else {
                    Identity::Contradicted
                };
            }
            source = rule.feed.as_deref();
        }
        let Some(source) = source else {
            return Identity::Unverified;
        };
        // One bounded fetch per distinct supported feed, independent of event or IP count.
        if !self.feeds.contains_key(source) {
            let evidence = self.load(source);
            self.feeds.insert(source.to_owned(), evidence);
        }
        match &self.feeds[source].snapshot {
            None => Identity::Unknown,
            Some(snapshot) if snapshot.contains(ip) => Identity::Verified,
            Some(_) => Identity::Contradicted,
        }
    }

    pub fn summary(&self) -> Value {
        let feeds = self
            .feeds
            .iter()
            .map(|(url, evidence)| {
                let snapshot = evidence.snapshot.as_ref();
                let fetched = snapshot.and_then(|s| jiff::Timestamp::from_second(s.fetched).ok());
                json!({
                    "source": url,"method":"HTTPS CIDRs",
                    "state": evidence.state,
                    "published": snapshot.map(|s| &s.published),
                    "fetchedAt": fetched.map(|t| t.to_string())
                })
            })
            .collect::<Vec<_>>();
        json!({
            "method":"current network evidence",
            "ownership": self.ownership.iter().map(|(asn,n)|json!({"asn":asn,"events":n,"source":"verification.json","method":"network ownership only"})).collect::<Vec<_>>(),
            "static":self.rules.iter().filter(|r|r.bot.is_some() && r.feed.is_none()).map(|r|json!({"bot":r.bot,"source":"verification.json","method":"local CIDRs"})).collect::<Vec<_>>(),
            "dns":self.dns.iter().map(|((bot,_),(at,state))|json!({"source":bot,"method":"PTR + forward DNS","state":state,"checkedAt":jiff::Timestamp::from_second(*at).unwrap().to_string()})).collect::<Vec<_>>(),
            "historicalIdentity": "unknown",
            "checkedAt": jiff::Timestamp::from_second(self.now).unwrap().to_string(),
            "dnsLimited":self.dns_limited,"networkAllowed": self.online,
            "feeds": feeds
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ip(s: &str) -> Option<IpAddr> {
        Some(s.parse().unwrap())
    }

    fn sample(_: &str) -> Result<Vec<u8>> {
        Ok(br#"{"creationTime":"2026-01-02T03:04:05","prefixes":[{"ipv6Prefix":"2001:4860:4801:10::/64"},{"ipv4Prefix":"66.249.64.0/27"}]}"#.to_vec())
    }

    #[test]
    fn product_boundaries_and_conflicts() {
        let c = crawlers::Catalog::default();
        let identify = |s: &str| c.identify(s);
        assert_eq!(identify("GPTBot/1 Bingbot/2"), "Ambiguous");
        assert_eq!(
            identify("Mozilla/5.0 (compatible; gOOgleBot/2.1; +http://www.google.com/bot.html)"),
            "Googlebot"
        );
        assert_eq!(
            identify("OAI-SearchBot/1.1; +https://openai.com/searchbot"),
            "OAI-SearchBot"
        );
        for s in [
            "fakeGooglebot",
            "https://openai.com/gptbot",
            "Googlebotish/1",
            "",
        ] {
            assert_eq!(identify(s), "Unknown");
        }
    }

    #[test]
    fn ranges_have_boundaries_provenance_and_expiry() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut checks = Checks::new(temp.path(), true)?;
        checks.fetch = sample;
        assert_eq!(
            checks.check("Googlebot", ip("66.249.64.31")),
            Identity::Verified
        );
        checks.fetch = |_| panic!("one lookup per feed");
        assert_eq!(
            checks.check("Googlebot-Image", ip("66.249.64.32")),
            Identity::Contradicted
        );
        assert_eq!(
            checks.check("Googlebot", ip("2001:4860:4801:10::aa")),
            Identity::Verified
        );
        assert_eq!(
            checks.check("Googlebot", ip("::ffff:66.249.64.2")),
            Identity::Verified
        );
        assert_eq!(
            checks.check("ClaudeBot", ip("8.8.8.8")),
            Identity::Unverified
        );
        assert_eq!(checks.check("Unknown", ip("8.8.8.8")), Identity::Unknown);
        assert_eq!(checks.check("bingbot", ip("127.0.0.1")), Identity::Unknown);
        assert_eq!(
            checks.check("bingbot", ip("2001:db8::1")),
            Identity::Unknown
        );
        assert_eq!(
            checks.check("bingbot", ip("3fff:123::2")),
            Identity::Unknown
        );
        assert_eq!(checks.check("bingbot", None), Identity::Unknown);
        let report = checks.summary();
        assert_eq!(report["historicalIdentity"], "unknown");
        assert_eq!(report["feeds"][0]["source"], GOOGLE);
        assert_eq!(report["feeds"][0]["state"], "downloaded");
        assert!(report["feeds"][0]["fetchedAt"].is_string());
        let mut offline = Checks::new(temp.path(), false)?;
        offline.fetch = |_| panic!("offline network access");
        assert_eq!(
            offline.check("Googlebot", ip("66.249.64.5")),
            Identity::Verified
        );
        assert_eq!(offline.summary()["feeds"][0]["state"], "cached");
        assert_eq!(offline.check("GPTBot", ip("8.8.8.8")), Identity::Unknown);
        let mut expired = Checks::new(temp.path(), false)?;
        expired.now += TTL;
        assert_eq!(
            expired.check("Googlebot", ip("66.249.64.5")),
            Identity::Unknown
        );
        expired.online = true;
        expired.fetch = |_| bail!("timeout");
        assert_eq!(expired.check("bingbot", ip("8.8.8.8")), Identity::Unknown);
        expired.fetch = |_| panic!("one attempt on failure");
        assert_eq!(expired.check("bingbot", ip("1.1.1.1")), Identity::Unknown);
        Ok(())
    }

    #[test]
    fn dns_confirmation_requires_available_current_evidence() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut checks = Checks::new(temp.path(), true)?;
        checks.lookup = |_, _| bail!("timeout");
        assert_eq!(checks.check("YandexBot", ip("8.8.8.8")), Identity::Unknown);
        checks.lookup = |_, _| Ok(true);
        assert_eq!(checks.check("YandexBot", ip("8.8.4.4")), Identity::Verified);
        checks.lookup = |_, _| Ok(false);
        assert_eq!(
            checks.check("Baiduspider", ip("1.1.1.1")),
            Identity::Contradicted
        );
        let mut offline = Checks::new(temp.path(), false)?;
        offline.lookup = |_, _| panic!("offline DNS");
        assert_eq!(
            offline.check("YandexBot", ip("8.8.4.4")),
            Identity::Verified
        );
        offline.now += 301;
        assert_eq!(
            offline.check("Baiduspider", ip("1.1.1.1")),
            Identity::Unknown
        );
        Ok(())
    }

    #[test]
    fn unusable_responses_are_never_negative_evidence() {
        for content in [
            r#"[]"#,
            r#"[{"ipv4Prefix":"bad"}]"#,
            r#"[{"ipv4Prefix":"0.0.0.0/0"}]"#,
            r#"[{"ipv4Prefix":"1.0.0.0/8"},{}]"#,
        ] {
            let body = format!(r#"{{"creationTime":"2026-01-01T00:00:00","prefixes":{content}}}"#);
            assert!(Snapshot::parse(GOOGLE, body.as_bytes(), 0).is_err());
        }
        assert!(Snapshot::parse(GOOGLE, &vec![0; MAX_BYTES as usize + 1], 0).is_err());
    }
}
