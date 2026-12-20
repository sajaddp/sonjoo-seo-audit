//! Only a reviewed prefix of the later rotation may be excluded. The raw
//! events and their source line numbers remain intact.
use super::*;

pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS rotations(
    source INTEGER PRIMARY KEY, previous INTEGER NOT NULL,
    boundary INTEGER NOT NULL, through INTEGER NOT NULL, excluded INTEGER NOT NULL DEFAULT 0);
    CREATE TEMP VIEW IF NOT EXISTS counted AS
    SELECT e.rowid AS event_id,e.* FROM events e LEFT JOIN rotations r USING(source)
    WHERE r.excluded IS NOT 1 OR e.line>r.through;";

pub(super) fn detect(db: &Connection, source: i64, budget: &mut Budget<'_>) -> Result<()> {
    let Some(previous) = db
        .query_row(
            "SELECT id FROM sources WHERE stream=? AND id<? ORDER BY id DESC LIMIT 1",
            params![budget.options.stream, source],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(());
    };
    // Scan outwards from the boundary with constant memory. A rolling
    // checksum only selects candidates. Confirm every full fingerprint below.
    let mut left =
        db.prepare("SELECT line,fingerprint FROM events WHERE source=? ORDER BY line DESC")?;
    let mut right =
        db.prepare("SELECT line,fingerprint FROM events WHERE source=? ORDER BY line")?;
    let mut a = left.query([previous])?;
    let mut b = right.query([source])?;
    let (mut x, mut y, mut power) = (0u64, 0u64, 1u64);
    let mut best = None;
    let mut n = 0;
    while let (Some(l), Some(r)) = (a.next()?, b.next()?) {
        budget.check()?;
        let word = |row: &rusqlite::Row<'_>| -> Result<u64> {
            Ok(u64::from_le_bytes(
                row.get_ref(1)?
                    .as_blob()?
                    .get(..8)
                    .context("Invalid event fingerprint")?
                    .try_into()?,
            ))
        };
        n += 1;
        x = x.wrapping_add(word(l)?.wrapping_mul(power));
        y = y.wrapping_mul(257).wrapping_add(word(r)?);
        power = power.wrapping_mul(257);
        if x == y {
            best = Some((n, l.get::<_, i64>(0)?, r.get::<_, i64>(0)?));
        }
    }
    if let Some((count, start, end)) = best {
        let mut suffix =
            db.prepare("SELECT fingerprint FROM events WHERE source=? AND line>=? ORDER BY line")?;
        let mut old = suffix.query(params![previous, start])?;
        let mut prefix =
            db.prepare("SELECT fingerprint FROM events WHERE source=? AND line<=? ORDER BY line")?;
        let mut new = prefix.query(params![source, end])?;
        for _ in 0..count {
            budget.check()?;
            if old.next()?.context("Missing suffix")?.get_ref(0)?
                != new.next()?.context("Missing prefix")?.get_ref(0)?
            {
                return Ok(());
            }
        }
        db.execute(
            "INSERT INTO rotations(source,previous,boundary,through) VALUES(?,?,?,?)",
            params![source, previous, count, end],
        )?;
    }
    Ok(())
}

pub(super) fn summary(db: &Connection) -> Result<Value> {
    let mut stmt = db.prepare(
        "SELECT s.id,s.overlaps,r.previous,coalesce(r.boundary,0),coalesce(r.excluded,0)
        FROM sources s LEFT JOIN rotations r ON r.source=s.id WHERE s.overlaps>0 ORDER BY s.id DESC LIMIT 256",
    )?;
    let mut rows = stmt.query([])?;
    let mut list = Vec::new();
    let excluded = db.query_row(
        "SELECT coalesce(sum(boundary),0) FROM rotations WHERE excluded=1",
        [],
        |row| row.get::<_, u64>(0),
    )?;
    let total = db.query_row("SELECT count(*) FROM sources WHERE overlaps>0", [], |row| {
        row.get::<_, usize>(0)
    })?;
    while let Some(row) = rows.next()? {
        let n = row.get::<_, u64>(3)?;
        let skip = row.get::<_, bool>(4)?;
        list.push(
            json!({"source":row.get::<_,i64>(0)?,"previous":row.get::<_,Option<i64>>(2)?,
            "boundary":n,"otherMatches":row.get::<_,u64>(1)?.saturating_sub(n),"excluded":skip}),
        );
    }
    let raw = db.query_row("SELECT coalesce(sum(events),0) FROM sources", [], |r| {
        r.get::<_, u64>(0)
    })?;
    Ok(
        json!({"raw":raw,"adjusted":raw-excluded,"rotationSources":total,"rotations":list,
        "policy":"Count repeats. Only explicitly confirmed rotation prefixes are excluded."}),
    )
}

impl Project {
    pub(super) fn overlap(&self, source: i64, exclude: bool) -> Result<Value> {
        ensure!(self.path.is_file(), "Unknown log project");
        let db = Connection::open(&self.path)?;
        schema(&db)?;
        ensure!(
            db.execute(
                "UPDATE rotations SET excluded=? WHERE source=? AND boundary>0",
                params![exclude, source]
            )? == 1,
            "No matching rotation boundary"
        );
        self.report(&db)
    }
}
