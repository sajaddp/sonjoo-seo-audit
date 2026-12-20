use super::*;

#[derive(Clone, Copy, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub(super) enum Interval {
    Day,
    Hour,
}

impl Interval {
    pub(super) fn label(self, clock: &display::Clock, at: i64) -> Result<String> {
        match self {
            Self::Day => utc_day(clock.day(at)?),
            Self::Hour => clock.hour(at),
        }
    }

    pub(super) fn collect(
        self,
        db: &Connection,
        q: &Query,
        clock: &display::Clock,
        from: Option<i64>,
        until: Option<i64>,
        check: &impl Fn() -> Result<()>,
    ) -> Result<Value> {
        let (first, last): (Option<i64>, Option<i64>) =
            db.query_row("SELECT min(at_us),max(at_us) FROM scope", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let Some((mut at, end)) = from.or(first).zip(until.or_else(|| last.map(|t| t + 1))) else {
            return Ok(json!({"interval":self,"buckets":[]}));
        };
        let paths = if q.separate {
            q.urls.iter().map(String::as_str).collect::<Vec<_>>()
        } else {
            vec![""]
        };
        let mut times = Vec::new();
        let width = match self {
            Self::Day => DAY,
            Self::Hour => DAY / 24,
        };
        // Step to the next wall-clock boundary or offset change, whichever
        // comes first. A repeated hour gets two offsets, a day stays one day.
        while at < end {
            check()?;
            let label = self.label(clock, at)?;
            let t = Timestamp::from_microsecond(at)?;
            let local = at + i64::from(clock.zone.to_offset(t).seconds()) * 1_000_000;
            let mut next = end.min(at + width - local.rem_euclid(width));
            if let Some(change) = clock.zone.following(t).next() {
                next = next.min(change.timestamp().as_microsecond());
            }
            ensure!(next > at, "Invalid time boundary");
            if let Some((previous, _, stop)) = times.last_mut()
                && *previous == label
            {
                *stop = next;
            } else {
                times.push((label, at, next));
            }
            if times.len() > 744 || times.len() * paths.len() > 1500 {
                return Ok(
                    json!({"interval":self,"buckets":[],"notice":"Narrow the time range or combine paths. Charts allow 744 intervals and 1,500 points."}),
                );
            }
            at = next;
        }
        let path = if q.separate { "url" } else { "''" };
        let mut stmt = db.prepare(&format!(
            "SELECT {METRICS},bucket,{path},sum(bytes >> 32),sum(bytes & 4294967295),
            count(*) FILTER(WHERE status<200),count(*) FILTER(WHERE status BETWEEN 200 AND 299),
            count(*) FILTER(WHERE status BETWEEN 300 AND 399),count(*) FILTER(WHERE status IS NULL)
            FROM scope GROUP BY bucket,{path}"
        ))?;
        let mut rows = stmt.query([])?;
        let mut values = BTreeMap::new();
        while let Some(row) = rows.next()? {
            check()?;
            let m = metrics(row, clock)?;
            let count = |i: usize| row.get::<_, u64>(i);
            values.insert((row.get::<_,String>(22)?,row.get::<_,String>(23)?),json!({
                "events":m["events"],"distinctUrls":m["distinctUrls"],"totalBytes":total_bytes(row)?,
                "byteSamples":m["bytes"]["samples"],"durationUs":m["durationUs"],
                "classes":{"1xx":count(26)?,"2xx":count(27)?,"3xx":count(28)?,"4xx":m["clientErrors"],"5xx":m["serverErrors"],"missing":count(29)?}
            }));
        }
        let mut buckets = Vec::with_capacity(times.len() * paths.len());
        for (time, start, stop) in times {
            for path in &paths {
                let mut b = values.remove(&(time.clone(),path.to_string())).unwrap_or_else(||json!({
                    "events":0,"distinctUrls":0,"totalBytes":null,"byteSamples":0,
                    "durationUs":{"samples":0,"average":null,"min":null,"max":null,"atOrAbove":0},
                    "classes":{"1xx":0,"2xx":0,"3xx":0,"4xx":0,"5xx":0,"missing":0}
                }));
                b["time"] = json!(time);
                b["from"] = json!(timestamp(start)?);
                b["until"] = json!(timestamp(stop)?);
                if q.separate {
                    b["url"] = json!(path);
                }
                buckets.push(b);
            }
        }
        ensure!(values.is_empty(), "Unmatched time bucket");
        Ok(json!({"interval":self,"buckets":buckets}))
    }
}
