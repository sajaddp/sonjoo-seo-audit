use super::*;
use regex::{Regex, RegexBuilder};

pub(super) struct Policy {
    pub catalog: crawlers::Catalog,
    selected: Option<crawlers::Selection>,
    include: Option<Regex>,
    exclude: Option<Regex>,
    pub settings: Value,
    pub id: String,
}

impl Policy {
    pub fn new(project: &Project, opt: &Options) -> Result<Self> {
        let compile = |pattern: &Option<String>| {
            pattern
                .as_deref()
                .map(|p| {
                    ensure!(
                        (1..=1024).contains(&p.len()),
                        "Expected a URL expression of 1–1024 bytes"
                    );
                    RegexBuilder::new(p)
                        .size_limit(1024 * 1024)
                        .build()
                        .map_err(|_| anyhow::anyhow!("Invalid or oversized URL expression"))
                })
                .transpose()
        };
        ensure!(
            opt.ignore_query_keys.len() <= 64
                && opt
                    .ignore_query_keys
                    .iter()
                    .all(|k| (1..=128).contains(&k.len())
                        && !k.contains(['&', '=', '?', '#'])
                        && !k.chars().any(char::is_whitespace)),
            "Expected up to 64 exact query keys"
        );
        let mut settings = json!({});
        let catalog = crawlers::Catalog::load(project.path.parent().unwrap())?;
        let selected = if let Some(spec) = &opt.bot {
            let bots = catalog.select(Some(spec), false)?;
            settings["bot"] = json!(bots.names());
            settings["definitions"] = catalog.summary();
            Some(bots)
        } else {
            None
        };
        if !opt.ignore_query_keys.is_empty() {
            settings["ignoreQueryKeys"] = json!(opt.ignore_query_keys);
        }
        if let Some(p) = &opt.include_url {
            settings["includeUrl"] = json!(p);
        }
        if let Some(p) = &opt.exclude_url {
            settings["excludeUrl"] = json!(p);
        }
        let id = if settings == json!({}) {
            "default".to_owned()
        } else {
            activity::token(&[], "scope", &settings.to_string())
        };
        Ok(Self {
            selected,
            catalog,
            include: compile(&opt.include_url)?,
            exclude: compile(&opt.exclude_url)?,
            settings,
            id,
        })
    }
    pub fn keeps(&self, row: &parse::Event<'_>) -> bool {
        if let Some(bots) = &self.selected
            && !bots.matches(self.catalog.identify(row.agent.unwrap_or_default()))
        {
            return false;
        }
        if self.include.is_none() && self.exclude.is_none() {
            return true;
        }
        let url = row.query.map(|query| format!("{}?{query}", row.target));
        let target = url.as_deref().unwrap_or(row.target);
        self.include.as_ref().is_none_or(|re| re.is_match(target))
            && !self.exclude.as_ref().is_some_and(|re| re.is_match(target))
    }
}

// NULL means use the exact variant. An empty blob denotes the bare path.
pub(super) fn grouped(
    keys: &[String],
    salt: &[u8],
    host: &str,
    path: &str,
    query: Option<&str>,
) -> Option<Vec<u8>> {
    if keys.is_empty() {
        return None;
    }
    let query = query?;
    let mut parts = query.split('&').filter(|p| {
        !keys
            .iter()
            .any(|k| k == p.split_once('=').map_or(*p, |(key, _)| key))
    });
    let Some(first) = parts.next() else {
        return Some(Vec::new());
    };
    let mut normalized = first.to_owned();
    for p in parts {
        normalized.push('&');
        normalized.push_str(p);
    }
    (normalized != query).then(|| variant_hash(salt, host, path, &normalized).to_vec())
}
