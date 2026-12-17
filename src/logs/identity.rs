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
const MAX_BYTES: u64 = 512 * 1024;

const BOTS: &[&str] = &[
    "Googlebot",
    "Googlebot-Image",
    "Googlebot-Video",
    "Googlebot-News",
    "bingbot",
    "GPTBot",
    "OAI-SearchBot",
    "ChatGPT-User",
    "ClaudeBot",
    "Claude-SearchBot",
    "Claude-User",
    "PerplexityBot",
    "Perplexity-User",
    "DuckDuckBot",
    "Applebot",
    "YandexBot",
    "Baiduspider",
    "Amazonbot",
    "CCBot",
    "Bytespider",
    "meta-externalagent",
    "MistralAI-User",
];

pub(super) fn identify(agent: &str) -> &'static str {
    let mut claim = None;
    // A URL in a comment (e.g. +https://openai.com/gptbot) is not a product.
    for token in
        agent.split(|c: char| c.is_ascii_whitespace() || matches!(c, '(' | ')' | ';' | ','))
    {
        let product = token.split('/').next().unwrap_or_default();
        if let Some(&bot) = BOTS.iter().find(|name| name.eq_ignore_ascii_case(product)) {
            if claim.is_some_and(|previous| previous != bot) {
                return "Unknown";
            }
            claim = Some(bot);
        }
    }
    claim.unwrap_or("Unknown")
}

fn provider(bot: &str) -> Option<&'static str> {
    match bot {
        "Googlebot" | "Googlebot-Image" | "Googlebot-Video" | "Googlebot-News" => Some(GOOGLE),
        "bingbot" => Some(BING),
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

fn download(url: &str) -> Result<Vec<u8>> {
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .build()?;
    let response = client.get(url).timeout(Duration::from_secs(4)).send()?;
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "Range list unavailable"
    );
    let mut buf = Vec::new();
    response.take(MAX_BYTES + 1).read_to_end(&mut buf)?;
    Ok(buf)
}

pub(super) struct Checks<'a> {
    root: &'a Path,
    now: i64,
    online: bool,
    feeds: BTreeMap<&'static str, Evidence>,
    fetch: fn(&str) -> Result<Vec<u8>>,
}

impl<'a> Checks<'a> {
    pub fn new(root: &'a Path, online: bool) -> Self {
        Self {
            root,
            now: jiff::Timestamp::now().as_second(),
            online,
            feeds: BTreeMap::new(),
            fetch: download,
        }
    }

    fn load(&self, source: &'static str) -> Evidence {
        let path = self.root.join(source.rsplit('/').next().unwrap());
        if let Some(snapshot) = File::open(&path)
            .ok()
            .and_then(|f| serde_json::from_reader::<_, Snapshot>(f.take(MAX_BYTES)).ok())
            && snapshot.source == source
            && (0..TTL).contains(&self.now.saturating_sub(snapshot.fetched))
            && !snapshot.ranges.is_empty()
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

    pub fn check(&mut self, bot: &str, ip: Option<IpAddr>) -> Identity {
        let Some(ip) = ip.map(|ip| ip.to_canonical()).filter(|ip| {
            // Exclude the IPv6 documentation ranges (RFC 3849 and RFC 9637).
            let documentation = matches!(ip, IpAddr::V6(v) if matches!(
                v.segments(), [0x2001, 0x0db8, ..] | [0x3fff, 0..=0x0fff, ..]
            ));
            !documentation && !crate::context::is_blocked_address(*ip)
        }) else {
            return Identity::Unknown;
        };
        let Some(source) = provider(bot) else {
            return if bot == "Unknown" {
                Identity::Unknown
            } else {
                Identity::Unverified
            };
        };
        // One bounded fetch per distinct supported feed, independent of event or IP count.
        if !self.feeds.contains_key(source) {
            let evidence = self.load(source);
            self.feeds.insert(source, evidence);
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
                    "source": url,
                    "state": evidence.state,
                    "published": snapshot.map(|s| &s.published),
                    "fetchedAt": fetched.map(|t| t.to_string())
                })
            })
            .collect::<Vec<_>>();
        json!({
            "method": "current provider IP ranges",
            "historicalIdentity": "unknown",
            "checkedAt": jiff::Timestamp::from_second(self.now).unwrap().to_string(),
            "networkAllowed": self.online,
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
            "GPTBot/1 Bingbot/2",
            "",
        ] {
            assert_eq!(identify(s), "Unknown");
        }
    }

    #[test]
    fn ranges_have_boundaries_provenance_and_expiry() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut checks = Checks::new(temp.path(), true);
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
        let mut offline = Checks::new(temp.path(), false);
        offline.fetch = |_| panic!("offline network access");
        assert_eq!(
            offline.check("Googlebot", ip("66.249.64.5")),
            Identity::Verified
        );
        assert_eq!(offline.summary()["feeds"][0]["state"], "cached");
        assert_eq!(offline.check("GPTBot", ip("8.8.8.8")), Identity::Unknown);
        let mut expired = Checks::new(temp.path(), false);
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
