//! Network evidence is optional. Only public addresses and provider hosts are queried.
use super::*;
use hickory_resolver::{
    TokioResolver,
    config::LookupIpStrategy,
    proto::rr::{RData, RecordType},
};
use std::net::{IpAddr, SocketAddr};

pub(super) fn public(ip: IpAddr) -> bool {
    !crate::context::is_blocked_address(ip.to_canonical())
        && !matches!(ip, IpAddr::V6(v) if matches!(
            v.segments(), [0x2001, 0x0db8, ..] | [0x3fff, 0..=0x0fff, ..]
        ))
}

pub(super) fn validate(source: &str) -> Result<url::Url> {
    let url = crate::context::validate_url(source)?;
    let host = url.domain().context("Use a public HTTPS feed hostname")?;
    ensure!(
        url.scheme() == "https"
            && url.port().is_none()
            && url.fragment().is_none()
            && url.query().is_none()
            && host.contains('.')
            && !host.ends_with('.')
            && !host.ends_with(".local")
            && !host.ends_with(".localhost"),
        "Expected a public HTTPS feed on port 443 without credentials or query"
    );
    Ok(url)
}

fn bounded<T>(lookup: impl AsyncFnOnce(TokioResolver) -> Result<T>) -> Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut builder = TokioResolver::builder_tokio()?;
            builder.options_mut().ip_strategy = LookupIpStrategy::Ipv4AndIpv6;
            tokio::time::timeout(Duration::from_secs(2), lookup(builder.build()?)).await?
        })
}

pub(super) fn download(source: &str) -> Result<Vec<u8>> {
    let url = validate(source)?;
    let host = url.domain().unwrap();
    let addresses = bounded(async |resolver| {
        let ips = resolver.lookup_ip(format!("{host}.")).await?;
        let addresses = ips
            .iter()
            .map(|ip| SocketAddr::new(ip, 443))
            .collect::<Vec<_>>();
        ensure!(
            !addresses.is_empty() && addresses.iter().all(|addr| public(addr.ip())),
            "Blocked address"
        );
        Ok(addresses)
    })?;
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .no_proxy()
        .resolve_to_addrs(host, &addresses)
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
    response
        .take(identity::MAX_BYTES + 1)
        .read_to_end(&mut buf)?;
    Ok(buf)
}

pub(super) fn suffixes(bot: &str) -> &'static [&'static str] {
    match bot {
        "YandexBot" => &[".yandex.ru", ".yandex.net", ".yandex.com"],
        "Baiduspider" => &[".baidu.com", ".baidu.jp"],
        _ => &[],
    }
}

fn approved(bot: &str, host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    host.split('.').all(|label| {
        !label.is_empty()
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) && suffixes(bot).iter().any(|suffix| host.ends_with(suffix))
}

fn confirms(ip: IpAddr, addresses: impl Iterator<Item = IpAddr>) -> Result<bool> {
    let mut found = false;
    for addr in addresses {
        if addr == ip {
            return Ok(true);
        }
        found |= addr.is_ipv4() == ip.is_ipv4();
    }
    ensure!(found, "No matching address family");
    Ok(false)
}

pub(super) fn dns(bot: &str, ip: IpAddr) -> Result<bool> {
    bounded(async |resolver| {
        let reverse = resolver.reverse_lookup(ip).await?;
        let mut names = reverse
            .answers()
            .iter()
            .filter_map(|record| match &record.data {
                RData::PTR(ptr) => Some(ptr.0.to_ascii()),
                _ => None,
            })
            .peekable();
        ensure!(names.peek().is_some(), "No PTR evidence");
        for (i, name) in names.enumerate() {
            ensure!(i < 4, "Too many PTRs");
            if !approved(bot, &name) {
                continue;
            }
            let ty = if ip.is_ipv4() {
                RecordType::A
            } else {
                RecordType::AAAA
            };
            let forward = resolver.lookup(name, ty).await?;
            if confirms(
                ip,
                forward.answers().iter().filter_map(|r| r.data.ip_addr()),
            )? {
                return Ok(true);
            }
        }
        Ok(false)
    })
}

#[test]
fn validate_provider_evidence() {
    assert!(approved("YandexBot", "spider.Yandex.NET."));
    assert!(approved("Baiduspider", "crawl.baidu.com"));
    for forged in [
        "notyandex.ru",
        "bot.yandex.ru.example.org",
        "bot..yandex.ru",
        "bot.yandex.ru..",
    ] {
        assert!(!approved("YandexBot", forged));
    }
    let ip = "2001:4860::1".parse().unwrap();
    assert!(confirms(ip, [ip].into_iter()).unwrap());
    assert!(!confirms(ip, ["2001:4860::2".parse().unwrap()].into_iter()).unwrap());
    assert!(confirms(ip, ["1.1.1.1".parse().unwrap()].into_iter()).is_err());
    for url in [
        "http://example.org",
        "https://127.0.0.1/",
        "https://[::1]/",
        "https://user@example.org",
        "https://host.local",
        "https://localhost",
    ] {
        assert!(validate(url).is_err());
    }
}
