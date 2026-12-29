//! Private JSON ranges for dashboard fields. Only schema positions replaced
//! during the scan may be read back. Never interpret arbitrary user objects
//! as file references.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};

pub(crate) struct Deferred {
    file: BufWriter<File>,
    position: u64,
}
impl Deferred {
    /// Keep only fields used to compute summaries, show attribution and
    /// select the representative. Every other detail is a private disk range.
    pub(crate) fn external(key: &str) -> bool {
        !matches!(
            key,
            "pageUrl"
                | "url"
                | "impact"
                | "recommendation"
                | "suggestion"
                | "brokenCount"
                | "declaredLinks"
                | "brokenLinks"
                | "brokenImages"
                | "errorUrls"
                | "resources"
                | "canonical"
                | "redirects"
                | "statusCode"
                | "passwordInputCount"
                | "isHttps"
                | "hasActiveMixed"
                | "indicators"
                | "isNoindexed"
                | "isInSitemap"
                | "finalStatusCode"
                | "finalUrl"
                | "redirectingLinkCount"
                | "redirectingLinks"
                | "longChainCount"
                | "shortChainCount"
                | "longChains"
                | "duplicateCount"
                // Site-wide reach is computed before deferred details are read back.
                | "checkedCount"
                | "clientErrorCount"
                | "serverErrorCount"
                | "redirectCount"
                | "canonicalisedCount"
                | "canonicalCheckedCount"
                | "disallowedCount"
                | "sitemapUrlCount"
                | "uncheckedRobotsCount"
                | "uniqueUrls"
                | "trackedUrlCount"
                | "orphanCount"
                | "eligibleCount"
                | "invalidCount"
                | "totalUrls"
                | "title"
                | "found"
                | "hasOgUrl"
                | "hasCanonical"
                | "pageType"
                | "manualReview"
                | "credentialEvidence"
                | "googleSearchAiControl"
                | "signals"
                | "sources"
                | "access"
                | "direct"
                | "references"
        )
    }
    pub(crate) fn new() -> Result<Self> {
        Ok(Self {
            file: BufWriter::new(tempfile::tempfile()?),
            position: 0,
        })
    }
    pub(crate) fn capture(
        &mut self,
        write: impl FnOnce(&mut dyn Write) -> Result<()>,
    ) -> Result<Value> {
        struct Count<'a>(&'a mut BufWriter<File>, &'a mut u64);
        impl Write for Count<'_> {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                let n = self.0.write(data)?;
                *self.1 = self
                    .1
                    .checked_add(n as u64)
                    .ok_or_else(|| io::Error::other("Report offset overflow"))?;
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                self.0.flush()
            }
        }
        let start = self.position;
        write(&mut Count(&mut self.file, &mut self.position))?;
        Ok(json!([start, self.position - start]))
    }
    fn range(&mut self, range: &Value) -> Result<io::Take<&mut File>> {
        let start = range[0].as_u64().context("Missing report offset")?;
        let len = range[1].as_u64().context("Missing report size")?;
        ensure!(
            len > 0
                && start
                    .checked_add(len)
                    .is_some_and(|end| end <= self.position),
            "Invalid report range"
        );
        self.file.seek(SeekFrom::Start(start))?;
        Ok(self.file.get_mut().take(len))
    }
    pub(super) fn copy(&mut self, range: &Value, out: &mut dyn Write) -> Result<()> {
        let mut data = self.range(range)?;
        io::copy(&mut data, out)?;
        ensure!(data.limit() == 0, "Incomplete report field");
        Ok(())
    }
    /// Only the selected MCP window requests owned evidence.
    pub(crate) fn restore(
        &mut self,
        row: &mut Value,
        retained: &mut crate::resource::OwnedDocument,
    ) -> Result<()> {
        serde_json::to_writer(&mut *retained, &row)?;
        let Some(details) = row.get_mut("details") else {
            return Ok(());
        };
        for (key, value) in details.as_object_mut().into_iter().flatten() {
            if Self::external(key) {
                let mut data = self.range(value)?;
                *value = retained.decode(&mut data)?;
                ensure!(data.limit() == 0, "Incomplete evidence field");
            }
        }
        Ok(())
    }
    /// Reconstruct the aggregate directly into the response spool. Nested
    /// unknown fields are always literal JSON and keep their original order.
    pub(crate) fn write(&mut self, value: &Value, out: &mut dyn Write) -> Result<()> {
        self.write_part(Part::Envelope, value, out)
    }
    fn write_part(&mut self, part: Part, value: &Value, out: &mut dyn Write) -> Result<()> {
        use Part::*;
        let Some(fields) = value.as_object() else {
            serde_json::to_writer(out, value)?;
            return Ok(());
        };
        out.write_all(b"{")?;
        for (i, (name, item)) in fields.iter().enumerate() {
            if i > 0 {
                out.write_all(b",")?;
            }
            serde_json::to_writer(&mut *out, name)?;
            out.write_all(b":")?;
            match (part, name.as_str()) {
                (Envelope, "result") => self.write_part(Report, item, out)?,
                (Report, "extras") => self.write_part(Extras, item, out)?,
                (Report, "coverage") => self.write_part(Coverage, item, out)?,
                (Coverage, "pages") | (Extras, "custom" | "linkScores") | (Report, "gate") => {
                    self.copy(item, out)?
                }
                (Report, "categoryResults") | (Category, "results") | (Row, "samplePages") => {
                    let children = item.as_array().context("Missing dashboard records")?;
                    out.write_all(b"[")?;
                    for (i, child) in children.iter().enumerate() {
                        if i > 0 {
                            out.write_all(b",")?;
                        }
                        self.write_part(
                            match part {
                                Report => Category,
                                Category => Row,
                                _ => Sample,
                            },
                            child,
                            out,
                        )?;
                    }
                    out.write_all(b"]")?;
                }
                (Row | Sample, "details") => self.write_part(Details, item, out)?,
                (Details, key) if Self::external(key) => self.copy(item, out)?,
                _ => serde_json::to_writer(&mut *out, item)?,
            }
        }
        out.write_all(b"}")?;
        Ok(())
    }
}
#[derive(Clone, Copy)]
enum Part {
    Envelope,
    Report,
    Extras,
    Coverage,
    Category,
    Row,
    Sample,
    Details,
}
