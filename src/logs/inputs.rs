//! Enumerate before writing. ZIP members are read in place and never extracted.
use super::*;
use zip::{read::OwnedZipFileEntry, unstable::read::ZipIterable};

pub(super) struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub member: Option<OwnedZipFileEntry>,
    pub skip: bool,
}

struct Batch {
    entries: Vec<Entry>,
    remaining: usize,
    expanded: u64,
}

impl Batch {
    fn count(&mut self) -> Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .context("Too many log entries (limit 256)")?;
        Ok(())
    }

    fn visit(
        &mut self,
        path: &Path,
        name: String,
        depth: usize,
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        budget.check()?;
        ensure!(
            depth <= 16 && name.len() <= 1024,
            "Log path too deep or long"
        );
        let meta = path.symlink_metadata();
        if depth > 0 {
            self.count()?;
            ensure!(
                !meta.as_ref().is_ok_and(|m| m.is_symlink()),
                "Linked log entries are forbidden"
            );
        }
        let hidden = depth > 0
            && path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .starts_with('.');
        if !hidden && meta.is_ok_and(|m| m.is_dir()) {
            let mut children = fs::read_dir(path)?
                .take(self.remaining + 1)
                .map(|e| Ok(e?.file_name()))
                .collect::<Result<Vec<_>>>()?;
            ensure!(
                children.len() <= self.remaining,
                "Too many log entries (limit 256)"
            );
            children.sort_unstable();
            for child in children {
                let child_name = child.to_str().context("Expected UTF-8 filenames")?;
                self.visit(
                    &path.join(&child),
                    format!("{name}/{child_name}"),
                    depth + 1,
                    budget,
                )?;
            }
        } else if !hidden && name.to_ascii_lowercase().ends_with(".zip") {
            let file = regular_file(path)?;
            ensure!(
                file.metadata()?.len() <= budget.options.input_mib * MIB,
                "Archive exceeds input budget"
            );
            let mut archive =
                ZipIterable::try_new(file, Default::default())?.enforce_header_consistency(true);
            ensure!(archive.len() <= self.remaining, "Too many ZIP entries");
            let start = self.entries.len();
            let mut seen = std::collections::BTreeSet::new();
            for member in archive.files()? {
                budget.check()?;
                self.count()?;
                let member = member?;
                let key = member.name()?;
                ensure!(
                    key.len() <= 1024
                        && !key.contains([':', '\\'])
                        && !key.chars().any(char::is_control)
                        && key
                            .strip_suffix('/')
                            .unwrap_or(&key)
                            .split('/')
                            .all(|s| !matches!(s, "" | "." | ".."))
                        && !member.is_symlink()
                        && !member.encrypted()
                        && seen.insert(key.to_string()),
                    "Unsafe, encrypted or duplicate ZIP entry"
                );
                self.expanded = self
                    .expanded
                    .checked_sub(member.size())
                    .context("ZIP expansion exceeds input budget")?;
                if member.is_dir() {
                    continue;
                }
                let skip = key
                    .split('/')
                    .any(|s| s.starts_with('.') || s == "__MACOSX")
                    || key.to_ascii_lowercase().ends_with(".zip");
                self.entries.push(Entry {
                    path: path.into(),
                    name: format!("{name}/{key}"),
                    skip,
                    member: Some(member.into()),
                });
            }
            self.entries[start..].sort_unstable_by(|a, b| a.name.cmp(&b.name));
        } else {
            if depth == 0 {
                self.count()?;
            }
            self.entries.push(Entry {
                path: path.into(),
                name,
                member: None,
                skip: hidden,
            });
        }
        Ok(())
    }
}

pub(super) fn expand(paths: &[PathBuf], budget: &mut Budget<'_>) -> Result<Vec<Entry>> {
    ensure!((1..=MAX_FILES).contains(&paths.len()), "Select 1–256 files");
    let mut batch = Batch {
        entries: Vec::new(),
        remaining: MAX_FILES,
        expanded: budget.options.input_mib * MIB,
    };
    for path in paths {
        batch.visit(
            path,
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            0,
            budget,
        )?;
    }
    ensure!(
        batch.entries.iter().any(|entry| !entry.skip),
        "No log files selected"
    );
    Ok(batch.entries)
}

impl Project {
    pub(super) fn preview(
        &self,
        paths: &[PathBuf],
        opt: &Options,
        cancel: &AtomicBool,
    ) -> Result<Value> {
        let format = opt.validate()?;
        let policy = policy::Policy::new(self, opt)?;
        let mut budget = Budget {
            cancel,
            options: opt,
            start: Instant::now(),
            last: Instant::now(),
            update: &|_| {},
            progress: Progress::default(),
        };
        let mut remaining = opt.input_mib * MIB;
        let mut files = Vec::new();
        for entry in expand(paths, &mut budget)? {
            let mut result =
                json!({"name":entry.name,"kept":0,"rejected":0,"excluded":0,"state":"skipped"});
            if !entry.skip {
                let mut file = regular_file(&entry.path)?;
                let limit = remaining.min(128 * 1024);
                ensure!(limit > 0, "Preview input budget reached");
                let input = reader(&mut file, &entry, &budget)?;
                let mut input = input.take(limit);
                let mut decoder = formats::Decoder::new(opt, &format);
                let (mut kept, mut rejected, mut excluded) = (0, 0, 0);
                let mut line = Vec::new();
                for number in 1..=128 {
                    budget.check()?;
                    line.clear();
                    let n = input.read_until(b'\n', &mut line)?;
                    if n == 0 {
                        break;
                    }
                    remaining -= n as u64;
                    if input.limit() == 0 && !line.ends_with(b"\n") {
                        break;
                    }
                    match decoder.record(
                        std::str::from_utf8(&line)
                            .ok()
                            .filter(|_| n <= MAX_LINE)
                            .map(|s| s.trim_end_matches(['\r', '\n'])),
                    ) {
                        formats::Record::Header => continue,
                        formats::Record::Invalid => {
                            rejected += 1;
                            if rejected == 1 {
                                result["firstRejectedLine"] = json!(number);
                            }
                        }
                        formats::Record::Event(row) => {
                            if !policy.keeps(&row) {
                                excluded += 1;
                                continue;
                            }
                            kept += 1;
                            if kept == 1 {
                                result["sample"] = json!({"line":number,"timestamp":activity::timestamp(row.time)?,"offset":row.zone,
                                    "status":row.status,"bytes":row.bytes,"durationUs":row.micros,"timeField":row.unit,
                                    "target":"[masked]","hasAgent":row.agent.is_some(),"hasIp":row.ip.is_some()});
                            }
                        }
                    }
                }
                result["excluded"] = json!(excluded);
                result["state"] = json!(if kept + excluded > 0 {
                    "preview"
                } else {
                    "check mapping"
                });
                result["kept"] = json!(kept);
                result["rejected"] = json!(rejected);
                result["format"] = json!(decoder.kind.name());
                result["mapping"] = json!(decoder.mapping());
                result["zone"] = json!(decoder.zone());
            }
            files.push(result);
        }
        Ok(json!({"state":"complete","files":files}))
    }
}
