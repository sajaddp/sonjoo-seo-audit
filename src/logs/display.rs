use super::*;
use jiff::{Timestamp, tz::TimeZone};
use std::net::IpAddr;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Preferences {
    pub zone: Option<String>,
    pub charts: Option<Vec<String>>,
}

impl Preferences {
    pub fn load(db: &Connection) -> Result<Self> {
        let raw: Option<String> = db
            .query_row("SELECT data FROM preferences WHERE id=1", [], |r| r.get(0))
            .optional()?;
        Ok(raw
            .map(|s| serde_json::from_str(&s))
            .transpose()?
            .unwrap_or_default())
    }
    pub fn validate(&self) -> Result<()> {
        self.clock(None)?;
        if let Some(charts) = &self.charts {
            ensure!(
                charts.iter().enumerate().all(|(i, k)| matches!(
                    k.as_str(),
                    "requests" | "urls" | "classes" | "bytes" | "duration"
                ) && !charts[..i].contains(k)),
                "Invalid chart selection"
            );
        }
        Ok(())
    }
    pub fn clock(&self, override_zone: Option<&str>) -> Result<Clock> {
        let name = override_zone.or(self.zone.as_deref()).unwrap_or("UTC");
        ensure!(
            name.len() <= 80 && !name.is_empty(),
            "Choose an IANA time zone"
        );
        Ok(Clock {
            name: name.into(),
            zone: TimeZone::get(name).context("Unknown IANA time zone")?,
        })
    }
}

impl Project {
    pub fn preferences(&self, prefs: Preferences) -> Result<Value> {
        ensure!(self.path.is_file(), "Unknown project");
        prefs.validate()?;
        let db = Connection::open(&self.path)?;
        schema(&db)?;
        db.execute(
            "INSERT OR REPLACE INTO preferences VALUES(1,?)",
            [serde_json::to_string(&prefs)?],
        )?;
        self.report(&db)
    }
}

pub(super) struct Clock {
    pub name: String,
    pub zone: TimeZone,
}
impl Clock {
    pub fn bound(&self, value: &Option<String>) -> Result<Option<i64>> {
        let Some(s) = value else {
            return Ok(None);
        };
        if s.parse::<Timestamp>().is_ok() {
            return activity::bound(value);
        }
        ensure!(
            matches!(s.len(), 16 | 19)
                && s.as_bytes()[10] == b'T'
                && !s[11..].contains(['+', '-', 'Z', '[']),
            "Expected local date and time or explicit UTC offset"
        );
        let timestamp = self
            .zone
            .to_ambiguous_timestamp(s.parse()?)
            .unambiguous()
            .context("Skipped or ambiguous local time. Supply an explicit UTC offset.")?;
        Ok(Some(timestamp.as_microsecond()))
    }
    pub fn day(&self, at: i64) -> Result<i64> {
        let offset = self
            .zone
            .to_offset(Timestamp::from_microsecond(at)?)
            .seconds();
        Ok((at + i64::from(offset) * 1_000_000).div_euclid(86_400_000_000))
    }
    pub fn hour(&self, at: i64) -> Result<String> {
        let t = Timestamp::from_microsecond(at)?;
        if self.name == "UTC" {
            return Ok(t.strftime("%FT%H:00Z").to_string());
        }
        Ok(t.to_zoned_datetime(self.zone.clone())
            .strftime("%FT%H:00%:z")
            .to_string())
    }
    pub fn display(&self, at: i64) -> Result<String> {
        if self.name == "UTC" {
            return activity::timestamp(at);
        }
        let t = Timestamp::from_microsecond(at)?;
        Ok(format!(
            "{}{}",
            self.zone.to_datetime(t),
            self.zone.to_offset(t)
        ))
    }
}

#[derive(Default)]
pub(super) struct Countries {
    pub vintage: Option<String>,
    networks: std::collections::BTreeMap<IpAddr, (IpNet, String)>,
}
impl Countries {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join("countries.csv");
        let mut table = Self::default();
        if path
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            return Ok(table);
        }
        let file = regular_file(&path)?;
        ensure!(
            file.metadata()?.len() <= 32 * MIB,
            "Country database exceeds 32 MiB"
        );
        let mut lines = BufReader::new(file.take(32 * MIB)).lines();
        let header = lines.next().context("Missing country database date")??;
        let date = header
            .strip_prefix("# ")
            .context("Use # YYYY-MM-DD")?
            .parse::<jiff::civil::Date>()?;
        table.vintage = Some(date.to_string());
        let today = TimeZone::UTC.to_datetime(Timestamp::now()).date();
        if !(0..=365).contains(&today.since(date)?.get_days()) {
            return Ok(table);
        }
        ensure!(
            lines.next().context("Missing country columns")?? == "network,country",
            "Expected network,country"
        );
        for line in lines {
            let line = line?;
            let (cidr, code) = line.split_once(',').context("Expected CIDR,country")?;
            let net = cidr.parse::<IpNet>()?;
            ensure!(
                code.len() == 2
                    && code.bytes().all(|b| b.is_ascii_uppercase())
                    && net.prefix_len() > 0
                    && net == net.trunc()
                    && table.networks.len() < 500_000
                    && table
                        .networks
                        .insert(net.network(), (net, code.into()))
                        .is_none(),
                "Invalid country entry"
            );
        }
        let mut last = None;
        for (addr, (net, _)) in &table.networks {
            ensure!(
                last.is_none_or(|n: IpNet| !n.contains(addr)),
                "Use non-overlapping country networks"
            );
            last = Some(*net);
        }
        Ok(table)
    }
    pub fn estimate(&self, ip: Option<IpAddr>) -> &str {
        let Some(ip) = ip.filter(|ip| network::public(*ip)) else {
            return "Unknown";
        };
        self.networks
            .range(..=ip)
            .next_back()
            .filter(|(_, (net, _))| net.contains(&ip))
            .map_or("Unknown", |(_, (_, code))| code)
    }
    pub fn summary(&self) -> Value {
        json!({"vintage":self.vintage,"available":!self.networks.is_empty(),"method":"local country estimate only"})
    }
}
