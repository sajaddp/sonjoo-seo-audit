//! Local-only exports from recorded inventory. No refetch or site publication.
use super::{MAX_SITEMAP_BYTES, MAX_URLS, sitemap_location};
use crate::explorer::{InventoryQuery, Source};
use crate::url_filter::{UrlFilter, UrlFilterOptions};
use anyhow::{Context, Result, ensure};
use quick_xml::escape::escape;
use serde_json::{Value, json};
use std::io::{Seek, Write};
use url::Origin;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const NS: &str = "http://www.sitemaps.org/schemas/sitemap/0.9";
const END: &str = "</urlset>\n";

pub(crate) fn filter(exclude: Vec<String>) -> Result<UrlFilter> {
    UrlFilter::new(UrlFilterOptions {
        exclude,
        ..Default::default()
    })
}

impl crate::storage::Store {
    /// Stream a ZIP with XML and a coverage manifest from a saved crawl.
    pub fn write_sitemaps(
        &self,
        id: &str,
        images: bool,
        exclude: Vec<String>,
        out: impl Write + Seek,
    ) -> Result<Value> {
        let source = self
            .inventory_source(id, false)?
            .context("No crawl inventory for this audit")?;
        write(
            &source,
            &InventoryQuery::parse(|_| None)?,
            &filter(exclude)?,
            images,
            out,
        )
    }
}

fn location(raw: &str, origin: &Origin, paths: &UrlFilter) -> Option<String> {
    let url = sitemap_location(raw)?;
    (url.origin() == *origin && url.as_str().len() < 2048 && paths.should_crawl(url.as_str()))
        .then(|| url.to_string())
}

pub(crate) fn write(
    source: &Source,
    selection: &InventoryQuery<'_>,
    paths: &UrlFilter,
    images: bool,
    out: impl Write + Seek,
) -> Result<Value> {
    let origin = source.header["scope"]["entry"]
        .as_str()
        .and_then(sitemap_location)
        .context("Missing verified crawl origin")?
        .origin();
    let mut zip = ZipWriter::new(out);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let namespace = if images {
        " xmlns:image=\"http://www.google.com/schemas/sitemap-image/1.1\""
    } else {
        ""
    };
    let start = format!("{XML}<urlset xmlns=\"{NS}\"{namespace}>\n");
    let prefix = if images { "image-sitemap" } else { "sitemap" };
    let name = |n: usize| format!("{prefix}-{n}.xml");
    let mut parts = 0usize;
    let mut size = 0usize;
    let mut count = 0usize;
    let mut selected = 0usize;
    let mut included = 0usize;
    let mut image_count = 0usize;
    let mut partial_images = false;
    let seen = crate::resource::temporary_database()?;
    seen.execute_batch("CREATE TABLE urls(url TEXT PRIMARY KEY) WITHOUT ROWID; BEGIN")?;
    let mut insert = seen.prepare("INSERT OR IGNORE INTO urls VALUES(?1)")?;
    source.visit("rows", |row| {
        if !selection.matches(row) {
            return Ok(());
        }
        selected += 1;
        let evidence = &row["sitemapEvidence"];
        if row["indexability"] != "indexable"
            || row["status"] != 200
            || row["finalStatus"] != 200
            || crate::explorer::measurement(row) != "measured"
            || !evidence.is_object()
        {
            if images && row["indexability"] == "indexable" {
                partial_images = true;
            }
            return Ok(());
        }
        let Some(url) = row["url"]
            .as_str()
            .and_then(|u| location(u, &origin, paths))
        else {
            return Ok(());
        };
        let mut line = format!("<url><loc>{}</loc>", escape(&url));
        if let Some(date) = evidence["lastmod"]
            .as_str()
            .and_then(super::parse_lastmod)
            .filter(|time| *time <= jiff::Timestamp::now())
        {
            line.push_str(&format!("<lastmod>{date}</lastmod>"));
        }
        let mut unique = std::collections::BTreeSet::new();
        if images {
            partial_images |= evidence["imagesIncomplete"] == true;
            for image in evidence["images"].as_array().into_iter().flatten() {
                if let Some(src) = image.as_str().and_then(|u| location(u, &origin, paths)) {
                    if unique.len() == 1000 {
                        partial_images = true;
                        break;
                    }
                    unique.insert(src);
                }
            }
            if unique.is_empty() {
                return Ok(());
            }
            for src in &unique {
                line.push_str(&format!(
                    "<image:image><image:loc>{}</image:loc></image:image>",
                    escape(src)
                ));
            }
        }
        if insert.execute([url])? == 0 {
            return Ok(());
        }
        line.push_str("</url>\n");
        if parts == 0 || count == MAX_URLS || size + line.len() + END.len() > MAX_SITEMAP_BYTES {
            if parts != 0 {
                zip.write_all(END.as_bytes())?;
            }
            parts += 1;
            ensure!(
                parts <= MAX_URLS,
                "Sitemap index limit reached. Narrow the export selection."
            );
            zip.start_file(name(parts), options)?;
            zip.write_all(start.as_bytes())?;
            size = start.len();
            count = 0;
        }
        zip.write_all(line.as_bytes())?;
        size += line.len();
        count += 1;
        included += 1;
        image_count += unique.len();
        Ok(())
    })?;
    if parts != 0 {
        zip.write_all(END.as_bytes())?;
    }
    if parts > 1 {
        zip.start_file(format!("{prefix}-index.xml"), options)?;
        let start = format!("{XML}<sitemapindex xmlns=\"{NS}\">\n");
        let end = "</sitemapindex>\n";
        zip.write_all(start.as_bytes())?;
        let mut bytes = start.len() + end.len();
        for n in 1..=parts {
            let url = format!("{}/{}", origin.ascii_serialization(), name(n));
            let line = format!("<sitemap><loc>{}</loc></sitemap>\n", escape(&url));
            bytes += line.len();
            ensure!(
                bytes <= MAX_SITEMAP_BYTES && url.len() < 2048,
                "Sitemap index exceeds protocol limits"
            );
            zip.write_all(line.as_bytes())?;
        }
        zip.write_all(end.as_bytes())?;
    }
    let coverage = &source.header["coverage"];
    let discovery = &coverage["discovery"];
    let partial = partial_images
        || included == 0
        || coverage["attempted"].as_u64().is_none()
        || coverage["attempted"] != coverage["measured"]
        || coverage["unclassifiedMembers"].as_u64().unwrap_or(0) > 0
        || discovery["sitemap"]["outOfScopeEntries"]
            .as_u64()
            .unwrap_or(0)
            > 0
        || coverage["notFetched"].as_u64().unwrap_or(0) > 0
        || discovery["unmeasured"].as_u64().unwrap_or(0) > 0
        || (discovery["sitemap"]["enabled"] == true && discovery["sitemap"]["complete"] != true);
    let summary = json!({"origin":origin.ascii_serialization(),"scope":source.header["scope"]["mode"],
        "coverage":if partial{"incomplete"}else{"recorded-scope-only"},"selected":selected,"included":included,"excluded":selected-included,
        "parts":parts,"images":image_count,"imageEvidenceIncomplete":partial_images,
        "placement":"Index URLs assume the origin root. Review the XML before publishing. No files have been uploaded."});
    zip.start_file("coverage.json", options)?;
    serde_json::to_writer_pretty(&mut zip, &summary)?;
    zip.finish()?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};
    use zip::ZipArchive;

    fn xml(bytes: &[u8], name: &str) -> String {
        let mut xml = String::new();
        ZipArchive::new(Cursor::new(bytes))
            .unwrap()
            .by_name(name)
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        xml
    }

    #[test]
    fn only_direct_verified_pages_and_same_origin_images_survive_exclusions() {
        let mut index = json!({"scope":{"entry":"https://example.org/map.xml","mode":"sitemap"},
            "coverage":{"attempted":7,"measured":6},"rows":[]});
        for (page, status) in [
            ("https://example.org/a?x=1&b=2", 200),
            ("https://example.org/a?x=1&b=2", 200),
            ("https://example.org/private/one", 200),
            ("https://other.org/page", 200),
            ("https://example.org/moved", 301),
            ("https://example.org/unverified", 200),
            ("https://example.org/no", 200),
        ] {
            let mut row = json!({"url":page,"status":status,"finalStatus":200,"indexability":"indexable",
                "sitemapEvidence":{"lastmod":"invalid","images":["https://example.org/image?a=1&b=2",
                "https://example.org/image?a=1&b=2","https://example.org/private/photo","https://other.org/image"]}});
            if page.ends_with("/unverified") {
                row["sitemapEvidence"] = Value::Null;
            }
            if page.ends_with("/no") {
                row["indexability"] = json!("noindex");
            }
            index["rows"].as_array_mut().unwrap().push(row);
        }
        let source = Source::borrowed(&index).unwrap();
        for images in [false, true] {
            let mut out = Cursor::new(Vec::new());
            let summary = write(
                &source,
                &InventoryQuery::parse(|_| None).unwrap(),
                &filter(vec!["/private/**".into()]).unwrap(),
                images,
                &mut out,
            )
            .unwrap();
            assert_eq!(summary["included"], 1);
            assert_eq!(summary["coverage"], "incomplete");
            let xml = xml(
                out.get_ref(),
                if images {
                    "image-sitemap-1.xml"
                } else {
                    "sitemap-1.xml"
                },
            );
            let parsed = super::super::parse_discovery_xml(&xml, None)
                .unwrap()
                .unwrap();
            assert!(parsed.namespaced);
            assert_eq!(parsed.count, 1);
            assert_eq!(parsed.invalid_locations, 0);
            assert!(xml.contains("<loc>https://example.org/a?x=1&amp;b=2</loc>"));
            assert!(!xml.contains("lastmod"));
            assert_eq!(
                xml.matches("<image:loc>https://example.org/image?a=1&amp;b=2</image:loc>")
                    .count(),
                usize::from(images)
            );
            assert!(!xml.contains("private") && !xml.contains("other.org"));
        }
    }

    #[test]
    fn split_at_protocol_entry_limit_and_index_both_files() {
        let db = crate::resource::temporary_database().unwrap();
        db.execute_batch("CREATE TABLE pages(data TEXT)").unwrap();
        db.execute("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<=?1)
            INSERT INTO pages SELECT json_object('url','https://example.org/'||i,'indexability','indexable',
            'status',200,'finalStatus',200,'sitemapEvidence',json_object('lastmod','2023-02-01')) FROM n",[MAX_URLS]).unwrap();
        let source = Source {
            header: json!({"scope":{"entry":"https://example.org/"},"coverage":{"attempted":50001,"measured":50001}}),
            run: Value::Null,
            rows: crate::explorer::SourceRows::Archived(db),
        };
        let mut out = Cursor::new(Vec::new());
        let summary = write(
            &source,
            &InventoryQuery::parse(|_| None).unwrap(),
            &filter(vec![]).unwrap(),
            false,
            &mut out,
        )
        .unwrap();
        assert_eq!(summary["parts"], 2);
        let index = xml(out.get_ref(), "sitemap-index.xml");
        assert_eq!(
            super::super::parse_sitemap_index(&index),
            [
                "https://example.org/sitemap-1.xml",
                "https://example.org/sitemap-2.xml"
            ]
        );
        assert_eq!(
            xml(out.get_ref(), "sitemap-1.xml").matches("<url>").count(),
            50_000
        );
        let second = xml(out.get_ref(), "sitemap-2.xml");
        assert_eq!(second.matches("<url>").count(), 1);
        assert!(second.contains("<lastmod>2023-02-01T00:00:00Z</lastmod>"));
    }
}
