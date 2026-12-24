//! Store independently compressed WARC members for CDX byte-range access.
use super::*;
use flate2::{Compression, write::GzEncoder};
use std::io::{Seek, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn key(url: &url::Url) -> String {
    let host = url.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let mut name = host.rsplit('.').collect::<Vec<_>>().join(",");
    if let Some(port) = url.port() {
        name.push_str(&format!(":{port}"))
    }
    name.push(')');
    name.push_str(if url.path() == "/" {
        "/"
    } else {
        url.path().trim_end_matches('/')
    });
    if url.query().is_some() {
        let mut pairs = url
            .query()
            .unwrap_or_default()
            .split('&')
            .collect::<Vec<_>>();
        pairs.sort_unstable();
        name.push('?');
        name.push_str(&pairs.join("&"));
    }
    name.to_ascii_lowercase()
}

struct Entry<'a, W> {
    out: &'a mut W,
    hash: Sha256,
    size: u64,
    path: &'static str,
}

impl<W: Write> Entry<'_, W> {
    fn append(&mut self, bytes: &[u8]) -> Result<()> {
        self.out.write_all(bytes)?;
        self.hash.update(bytes);
        self.size += bytes.len() as u64;
        Ok(())
    }
    fn finish(self) -> Value {
        json!({"path":self.path,"name":self.path.rsplit('/').next(),"bytes":self.size,"hash":format!("sha256:{}",hex::encode(self.hash.finalize()))})
    }
}

fn entry<'a, W: Write + Seek>(
    zip: &'a mut ZipWriter<W>,
    path: &'static str,
) -> Result<Entry<'a, ZipWriter<W>>> {
    zip.start_file(
        path,
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )?;
    Ok(Entry {
        out: zip,
        hash: Sha256::new(),
        size: 0,
        path,
    })
}

pub(crate) fn export(db: &Connection, id: &str, out: impl Write + Seek) -> Result<()> {
    let index = crate::resource::scratch()?;
    index.execute_batch("CREATE TABLE cdx(line TEXT); CREATE TABLE pages(line TEXT); BEGIN")?;
    let mut zip = ZipWriter::new(out);
    let mut archive = entry(&mut zip, "archive/crawl.warc.gz")?;
    let mut page = 0;
    warc::visit(db, id, |bytes, response| {
        let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
        gzip.write_all(bytes)?;
        let member = gzip.finish()?;
        if let Some(row) = response {
            let time: String = row
                .date
                .chars()
                .filter(char::is_ascii_digit)
                .take(14)
                .collect();
            let url = row.url.as_str();
            let record = json!({"url":url,"mime":row.mime,"status":row.status.to_string(),
                "digest":format!("sha256:{}",row.hash),"length":member.len().to_string(),"offset":archive.size.to_string(),"filename":"crawl.warc.gz"});
            index.execute(
                "INSERT INTO cdx VALUES(?)",
                [format!("{} {time} {record}\n", key(row.url))],
            )?;
            if row.page {
                page += 1;
                let data = json!({"id":format!("p{page}"),"url":url,"ts":row.date,"title":url});
                index.execute("INSERT INTO pages VALUES(?)", [format!("{data}\n")])?;
            }
        }
        archive.append(&member)
    })?;
    let mut resources = vec![archive.finish()];
    for (path, sql) in [
        ("indexes/index.cdx", "SELECT line FROM cdx ORDER BY line"),
        ("pages/pages.jsonl", "SELECT line FROM pages ORDER BY rowid"),
    ] {
        let mut file = entry(&mut zip, path)?;
        if path.starts_with("pages/") {
            file.append(b"{\"format\":\"json-pages-1.0\",\"id\":\"pages\",\"hasText\":false}\n")?;
        }
        let mut query = index.prepare(sql)?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            file.append(row.get_ref(0)?.as_str()?.as_bytes())?;
        }
        resources.push(file.finish());
    }
    let package = serde_json::to_vec(
        &json!({"profile":"data-package","wacz_version":"1.1.1","title":format!("Sonjoo crawl {id}"),
        "software":concat!("Sonjoo ",env!("CARGO_PKG_VERSION")),"created":jiff::Timestamp::now().to_string(),"resources":resources}),
    )?;
    let mut manifest = entry(&mut zip, "datapackage.json")?;
    manifest.append(&package)?;
    let digest = manifest.finish();
    entry(&mut zip, "datapackage-digest.json")?.append(&serde_json::to_vec(
        &json!({"path":digest["path"],"hash":digest["hash"]}),
    )?)?;
    zip.finish()?;
    Ok(())
}

#[test]
fn wacz_members_are_seekable_and_hashed() -> Result<()> {
    use std::io::{Cursor, Read};
    let db = crate::resource::temporary_database()?;
    db.execute_batch(
        "CREATE TABLE audits(audit_id TEXT PRIMARY KEY);INSERT INTO audits VALUES('a');",
    )?;
    db.execute_batch(SCHEMA)?;
    let cap = Capture::new(1, true)?;
    for (kind, path) in [("warc-http", "/page"), ("warc-desktop", "/icon.png")] {
        cap.record(
            &format!("https://example.test{path}"),
            kind,
            Some(path.as_bytes()),
            json!({"status":200,"headers":{"content-type":"text/html"}}),
        );
    }
    cap.persist(&db, "a")?;
    let mut bytes = Cursor::new(Vec::new());
    export(&db, "a", &mut bytes)?;
    let mut zip = zip::ZipArchive::new(bytes)?;
    let manifest: Value = serde_json::from_reader(zip.by_name("datapackage.json")?)?;
    for resource in manifest["resources"].as_array().unwrap() {
        let mut data = Vec::new();
        zip.by_name(resource["path"].as_str().unwrap())?
            .read_to_end(&mut data)?;
        assert_eq!(
            resource["hash"],
            format!("sha256:{}", hex::encode(Sha256::digest(data)))
        );
    }
    let mut archive = Vec::new();
    zip.by_name("archive/crawl.warc.gz")?
        .read_to_end(&mut archive)?;
    let mut index = String::new();
    zip.by_name("indexes/index.cdx")?
        .read_to_string(&mut index)?;
    assert_eq!(index.lines().count(), 2);
    for line in index.lines() {
        let row: Value = serde_json::from_str(line.splitn(3, ' ').nth(2).unwrap())?;
        let offset: usize = row["offset"].as_str().unwrap().parse()?;
        let len: usize = row["length"].as_str().unwrap().parse()?;
        let mut text = String::new();
        flate2::read::GzDecoder::new(&archive[offset..offset + len]).read_to_string(&mut text)?;
        assert!(text.contains(row["url"].as_str().unwrap()));
    }
    Ok(())
}
