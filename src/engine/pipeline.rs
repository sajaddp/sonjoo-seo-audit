//! Private, exact capture records for an audit whose page data outlives its DOM.
use super::spooled::{BLOCK_BYTES, FrameEncoder, FrameReader, parse_row};
use crate::{
    context::{
        Context, ContextAccess, CrawlBodies, CrawlBodySource, FetchedPage, Fetcher, LinkInfo,
        TlsObservation,
    },
    resource::{JsonCost, Reservation},
    rules::group1::CrawlLinksCache,
    sitemap::{SharedSitemapInventory, apply_inventory},
    url_filter::UrlFilterOptions,
};
use anyhow::{Context as _, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    sync::{Arc, Mutex},
};
use url::Url;

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Record {
    offset: u64,
    stored_bytes: u64,
    decoded_bytes: usize,
}

/// One disk row per capture. The transport, filters and site-wide sitemap
/// belong to the run and are shared across all ordinal lookups.
#[derive(Serialize, Deserialize)]
pub(crate) struct SpoolPage {
    pub(crate) url: Url,
    pub(crate) status: u16,
    pub(crate) now: Option<i64>,
    pub(crate) collect_tls: bool,
    body: Record,
    evidence: Record,
    response_time_bits: u64,
    #[serde(rename = "redirectChain")]
    redirect_chain: Vec<Value>,
    robots_txt: Option<String>,
    robots_response_status: Option<u16>,
    sitemap_content: Option<Arc<str>>,
    sitemap_urls: Option<Arc<Vec<String>>>,
    sitemap_entries: Arc<Vec<Value>>,
    sitemap_documents: Arc<Vec<Value>>,
    sitemap_inventory: Option<Arc<Value>>,
}

pub(crate) struct CrawlMetadata {
    pub(crate) robots: crate::crawler::robots_store::Policies,
    pub(crate) sitemap: Option<Arc<SharedSitemapInventory>>,
    pub(crate) sitemap_origin: Option<url::Origin>,
    pub(crate) inventory_lease: Option<Arc<crate::resource::OwnedDocument>>,
}

impl SpoolPage {
    /// The fields Explorer reads from the snapshot of a fresh crawl.
    pub(crate) fn snapshot_observation(self) -> (Url, Value) {
        let mut row = json!({
            "url": self.url, "loadTime": f64::from_bits(self.response_time_bits), "headers": {}
        });
        if self.redirect_chain.len() > 1 {
            row["redirectChain"] = Value::Array(self.redirect_chain);
        }
        (self.url, row)
    }
}

#[derive(Serialize, Deserialize)]
enum JsonEvidence {
    Missing,
    Recorded(Value),
}

impl From<Option<Value>> for JsonEvidence {
    fn from(value: Option<Value>) -> Self {
        value.map_or(Self::Missing, Self::Recorded)
    }
}

impl JsonEvidence {
    fn into_option(self) -> Option<Value> {
        match self {
            Self::Missing => None,
            Self::Recorded(value) => Some(value),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Evidence {
    headers: HashMap<String, String>,
    rendered_html: Option<String>,
    crawl_rendered_links: Option<Vec<LinkInfo>>,
    mobile_html: Option<String>,
    cwv: JsonEvidence,
    tls_observation: Option<TlsObservation>,
    coverage: JsonEvidence,
    assets: Option<Vec<Value>>,
    probes: JsonEvidence,
    #[serde(default)]
    private_snapshot: bool,
    cookies: Option<Vec<Value>>,
    render_diagnostics: JsonEvidence,
}

pub struct SpoolCollected {
    pub(crate) pages: PageSpool,
    pub(crate) attempted: usize,
    pub(crate) failures: usize,
    pub(crate) crawl_report: Value,
    pub(crate) page_records: crate::crawl_inventory::Inventory,
    pub(crate) crawl_snapshot: Option<Value>,
}

impl SpoolCollected {
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
    pub fn page_at(&self, ordinal: usize) -> Result<Context> {
        self.pages.read(ordinal)
    }
    pub fn visit_records(&self, visit: impl FnMut(Value) -> Result<()>) -> Result<()> {
        self.page_records.visit_records(visit)
    }
}

pub(super) struct AuditInput {
    pub(super) pages: AnalysisPages,
    pub(super) attempted: usize,
    pub(super) failures: usize,
    pub(super) crawl_report: Value,
    pub(super) page_records: crate::crawl_inventory::Inventory,
    pub(super) crawl_snapshot: Option<Value>,
}

impl From<SpoolCollected> for AuditInput {
    fn from(collected: SpoolCollected) -> Self {
        Self {
            pages: AnalysisPages::from_spool(collected.pages),
            attempted: collected.attempted,
            failures: collected.failures,
            crawl_report: collected.crawl_report,
            page_records: collected.page_records,
            crawl_snapshot: collected.crawl_snapshot,
        }
    }
}

impl TryFrom<super::Collected> for AuditInput {
    type Error = anyhow::Error;
    fn try_from(collected: super::Collected) -> Result<Self> {
        let page_records = crate::crawl_inventory::Inventory::import(
            &collected.page_records,
            collected.crawl_snapshot.as_ref().unwrap_or(&Value::Null),
        )?;
        Ok(Self {
            pages: AnalysisPages::Memory(collected.pages),
            attempted: collected.attempted,
            failures: collected.failures,
            crawl_report: collected.crawl_report,
            page_records,
            crawl_snapshot: collected.crawl_snapshot,
        })
    }
}

pub(crate) type PageObserver = Box<dyn FnMut(&Context) + Send + Sync>;

pub(crate) struct PageSpool {
    pub(crate) observer: Option<PageObserver>,
    pub(crate) budget: crate::resource::MemoryBudget,
    file: Arc<Mutex<File>>,
    body_index: Arc<Mutex<File>>,
    index: Mutex<rusqlite::Connection>,
    len: usize,
    capture_end: u64,
    fetcher: Option<Fetcher>,
    pub(crate) filters: UrlFilterOptions,
    pub(crate) started_at: Option<i64>,
    pub(crate) shared_sitemap: Option<Arc<crate::sitemap::Rows>>,
    pub(crate) shared_urls: Option<Arc<Vec<String>>>,
    pub(crate) shared_robots: Option<Arc<str>>,
    pub(crate) metadata: Option<CrawlMetadata>,
    encoder: FrameEncoder,
    pending: Vec<u8>,
    // Snapshot fields such as robots and crawl options survive both input passes.
    pub(crate) snapshot_charge: crate::resource::json::Record,
}

impl PageSpool {
    pub(crate) fn new() -> Result<Self> {
        let file = tempfile::tempfile().context("Could not create temporary captured pages")?;
        let body_index =
            tempfile::tempfile().context("Could not create temporary capture index")?;
        // Only this spool reads the disposable index. Durable checkpoints
        // are committed separately by the crawl journal.
        let index = crate::resource::scratch()?;
        index.execute_batch(
            "CREATE TABLE captures(id INTEGER PRIMARY KEY, cost INTEGER NOT NULL,
                                   url TEXT NOT NULL, data BLOB NOT NULL);",
        )?;
        Ok(Self {
            observer: None,
            budget: crate::resource::MemoryBudget::new(false, crate::resource::AUTOMATIC)?,
            file: Arc::new(Mutex::new(file)),
            body_index: Arc::new(Mutex::new(body_index)),
            index: Mutex::new(index),
            len: 0,
            capture_end: 0,
            fetcher: None,
            filters: Default::default(),
            started_at: None,
            shared_urls: None,
            shared_sitemap: None,
            shared_robots: None,
            snapshot_charge: Default::default(),
            metadata: None,
            encoder: FrameEncoder::default(),
            pending: Vec::with_capacity(BLOCK_BYTES),
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn entry(&self, ordinal: usize) -> Result<(Reservation, SpoolPage)> {
        let index = self
            .index
            .lock()
            .map_err(|_| anyhow!("Capture index lock failed"))?;
        // A SELECT of the BLOB can materialize it in SQLite before we get a row.
        // Admit the cost recorded by the sole writer before fetching any payload.
        let mut costs = index.prepare_cached("SELECT cost FROM captures WHERE id=?1")?;
        let cost = costs
            .query([ordinal])?
            .next()?
            .context("Captured page is missing")?
            .get(0)?;
        let lease = self.budget.acquire("capture metadata", cost)?;
        let mut stmt = index.prepare_cached("SELECT data FROM captures WHERE id=?1")?;
        let mut rows = stmt.query([ordinal])?;
        let row = rows.next()?.context("Captured page is missing")?;
        Ok((lease, serde_json::from_slice(row.get_ref(0)?.as_blob()?)?))
    }

    pub(crate) fn url(&self, ordinal: usize) -> Result<String> {
        let index = self
            .index
            .lock()
            .map_err(|_| anyhow!("Capture index lock failed"))?;
        let mut stmt = index.prepare_cached("SELECT url FROM captures WHERE id=?1")?;
        Ok(stmt.query_row([ordinal], |row| row.get(0))?)
    }

    pub(crate) fn append(&mut self, context: Context) -> Result<usize> {
        if let Some(observer) = &mut self.observer {
            observer(&context);
        }
        let evidence = Evidence {
            headers: context.headers,
            rendered_html: context.rendered_html,
            crawl_rendered_links: context.crawl_rendered_links,
            mobile_html: context.mobile_html,
            cwv: context.cwv.into(),
            tls_observation: context.tls_observation,
            coverage: context.coverage.into(),
            assets: context.assets,
            probes: context.probes.into(),
            private_snapshot: context.private_snapshot,
            cookies: context.cookies,
            render_diagnostics: context.render_diagnostics.into(),
        };
        // Release the parsed document before persisting its original bytes.
        drop(context.document);
        let mut handle = self
            .file
            .lock()
            .map_err(|_| anyhow!("Temporary captured page file lock failed"))?;
        let file = &mut *handle;
        let start = file.seek(SeekFrom::End(0))?;
        let body = write_record(
            file,
            &mut self.encoder,
            &mut self.pending,
            start,
            |writer| {
                writer.write_all(context.html.as_bytes())?;
                Ok(())
            },
        )?;
        let start = body
            .offset
            .checked_add(body.stored_bytes)
            .context("Captured page offset overflow")?;
        let evidence = write_record(
            file,
            &mut self.encoder,
            &mut self.pending,
            start,
            |writer| {
                serde_json::to_writer(writer, &evidence)?;
                Ok(())
            },
        )?;
        drop(handle);
        if self.len == 0 {
            self.fetcher = Some(context.fetcher);
            self.filters = context.url_filter_options;
        }
        let shared = self
            .shared_urls
            .get_or_insert_with(|| Arc::clone(&context.sitemap_urls));
        let page = SpoolPage {
            url: context.url,
            status: context.status,
            now: context.now,
            collect_tls: context.collect_tls,
            body,
            evidence,
            response_time_bits: context.response_time_ms.to_bits(),
            redirect_chain: context.redirect_chain,
            robots_txt: context.robots_txt,
            robots_response_status: context.robots_response_status,
            sitemap_content: context.sitemap_content,
            sitemap_urls: (!Arc::ptr_eq(shared, &context.sitemap_urls)
                && !(self.shared_sitemap.is_none()
                    && shared.is_empty()
                    && context.sitemap_urls.is_empty()))
            .then_some(context.sitemap_urls),
            sitemap_entries: context.sitemap_entries,
            sitemap_documents: context.sitemap_documents,
            sitemap_inventory: context.sitemap_inventory,
        };
        self.index_page(&page)
    }

    fn index_page(&mut self, page: &SpoolPage) -> Result<usize> {
        let end = page
            .evidence
            .offset
            .checked_add(page.evidence.stored_bytes)
            .context("Capture offset overflow")?;
        let body = page.body;
        let ordinal = self.len;
        {
            let mut index = self
                .body_index
                .lock()
                .map_err(|_| anyhow!("Capture index lock failed"))?;
            index.seek(SeekFrom::Start(body_index_offset(ordinal)?))?;
            let fields = [
                body.offset.to_le_bytes(),
                body.stored_bytes.to_le_bytes(),
                u64::try_from(body.decoded_bytes)?.to_le_bytes(),
            ];
            index.write_all(fields.as_flattened())?;
        }
        let data = serde_json::to_vec(page)?;
        let cost = JsonCost::estimate(&data)?;
        self.index
            .get_mut()
            .map_err(|_| anyhow!("Capture index lock failed"))?
            .prepare_cached("INSERT INTO captures(id,cost,url,data) VALUES (?1,?2,?3,?4)")?
            .execute(rusqlite::params![ordinal, cost, page.url.as_str(), data])?;
        self.capture_end = end;
        self.len += 1;
        Ok(ordinal)
    }

    pub(crate) fn attach_capture(&mut self, file: File, started_at: i64) {
        self.file = Arc::new(Mutex::new(file));
        self.started_at = Some(started_at);
    }

    // Only the append-only frame file survives restart. Rebuild both temporary
    // indexes from the small references committed alongside the frontier.
    pub(crate) fn restore_capture(
        &mut self,
        saved: Value,
        fetcher: &Fetcher,
        filters: &UrlFilterOptions,
    ) -> Result<()> {
        let page: SpoolPage = serde_json::from_value(saved)?;
        ensure!(
            page.body.offset == self.capture_end
                && page.body.offset.checked_add(page.body.stored_bytes)
                    == Some(page.evidence.offset),
            "Inconsistent audit capture offsets"
        );
        if self.is_empty() {
            self.fetcher = Some(fetcher.clone());
            self.filters = filters.clone();
            self.shared_urls = Some(Arc::default());
        }
        self.index_page(&page)?;
        Ok(())
    }

    pub(crate) fn finish_replay(&self) -> Result<()> {
        let end = self.capture_end;
        let file = self
            .file
            .lock()
            .map_err(|_| anyhow!("Capture lock failed"))?;
        ensure!(
            file.metadata()?.len() >= end,
            "Missing committed audit evidence"
        );
        // A crash between file sync and transaction commit can leave an orphan tail.
        file.set_len(end)?;
        Ok(())
    }

    pub(crate) fn checkpoint(&self, ordinal: usize, depth: usize) -> Result<(Reservation, Value)> {
        self.file
            .lock()
            .map_err(|_| anyhow!("Capture lock failed"))?
            .sync_data()?;
        let (lease, page) = self.entry(ordinal)?;
        let mut reference = serde_json::to_value(page)?;
        reference["depth"] = json!(depth);
        Ok((lease, reference))
    }

    pub(crate) fn read(&self, ordinal: usize) -> Result<Context> {
        let (mut lease, page) = self.entry(ordinal)?;
        // Allow decoded buffers, JSON conversion, DOM and link construction to
        // coexist. Parser expansion is an estimate, not an allocator guarantee.
        let bytes = page
            .body
            .decoded_bytes
            .checked_add(page.evidence.decoded_bytes)
            .and_then(|n| n.checked_mul(8))
            .and_then(|n| n.checked_add(4 * BLOCK_BYTES))
            .context("resource-exhausted: capture size overflow")?;
        lease.grow("capture decode", bytes)?;
        let mut handle = self
            .file
            .lock()
            .map_err(|_| anyhow!("Temporary captured page file lock failed"))?;
        let html = String::from_utf8(read_record(&mut handle, page.body)?)?;
        let bytes = read_record(&mut handle, page.evidence)?;
        drop(handle);
        let structural = JsonCost::estimate(&bytes)?.saturating_sub(bytes.len().saturating_mul(8));
        let markup = crate::resource::html_cost(
            &html,
            crate::context::final_response_url(&page.url, &page.redirect_chain).as_str(),
        )?
        .saturating_sub(html.len().saturating_mul(8));
        lease.grow(
            "capture structure",
            structural
                .checked_add(markup)
                .context("resource-exhausted: capture structure overflow")?,
        )?;
        let evidence: Evidence = parse_row(&bytes)?;
        drop(bytes);
        let mut restored = Context::from_page(
            FetchedPage {
                url: page.url,
                html,
                bytes: Vec::new(),
                headers: evidence.headers,
                status: page.status,
                response_time_ms: f64::from_bits(page.response_time_bits),
                redirect_chain: page.redirect_chain,
            },
            self.fetcher.clone().context("Missing capture transport")?,
        );
        restored.crawl_rendered_links = evidence.crawl_rendered_links;
        restored.mobile_html = evidence.mobile_html;
        restored.cwv = evidence.cwv.into_option();
        restored.tls_observation = evidence.tls_observation;
        restored.coverage = evidence.coverage.into_option();
        restored.assets = evidence.assets;
        restored.probes = evidence.probes.into_option();
        restored.private_snapshot = evidence.private_snapshot;
        restored.cookies = evidence.cookies;
        restored.render_diagnostics = evidence.render_diagnostics.into_option();
        restored.robots_response_status = page.robots_response_status;
        restored.sitemap_content = page.sitemap_content;
        if page.sitemap_urls.is_none() {
            restored.sitemap_rows = self.shared_sitemap.clone();
        }
        restored.sitemap_urls = page
            .sitemap_urls
            .or_else(|| self.shared_urls.clone())
            .context("Missing sitemap URL inventory")?;
        restored.sitemap_entries = page.sitemap_entries;
        restored.sitemap_documents = page.sitemap_documents;
        restored.sitemap_inventory = page.sitemap_inventory;
        if let Some(body) = page.robots_txt {
            // The row already covers the owned text. Only add the parser allowance.
            let cost = crate::crawler::robots_store::evidence_cost(&body)?;
            lease.grow("robots.txt evidence", cost - body.len())?;
            restored.robots_txt = Some(body);
        } else if let Some(body) = &self.shared_robots {
            lease.grow(
                "robots.txt evidence",
                crate::crawler::robots_store::evidence_cost(body)?,
            )?;
            restored.robots_txt = Some(body.to_string());
        }
        restored.capture_lease = Some(lease);
        if let Some(html) = &evidence.rendered_html {
            restored.admit_rendered_document(html)?;
        }
        restored.rendered_html = evidence.rendered_html;
        if let Some(metadata) = &self.metadata {
            metadata.robots.apply(&mut restored)?;
            if let Some(sitemap) = metadata.sitemap.as_ref().filter(|_| {
                metadata
                    .sitemap_origin
                    .as_ref()
                    .is_none_or(|o| *o == restored.url.origin())
            }) {
                restored.inventory_lease = metadata.inventory_lease.clone();
                apply_inventory(&mut restored, sitemap);
            }
        }
        restored.now = self.started_at.or(page.now);
        restored.collect_tls = self.started_at.is_some() || page.collect_tls;
        restored.url_filter_options = self.filters.clone();
        Ok(restored)
    }

    pub(crate) fn body_source(&self) -> Arc<dyn CrawlBodySource> {
        Arc::new(PageBodies {
            budget: self.budget.clone(),
            file: Arc::clone(&self.file),
            index: Arc::clone(&self.body_index),
            len: self.len,
        })
    }
}

struct PageBodies {
    budget: crate::resource::MemoryBudget,
    file: Arc<Mutex<File>>,
    index: Arc<Mutex<File>>,
    len: usize,
}

fn body_index_offset(ordinal: usize) -> Result<u64> {
    u64::try_from(ordinal)?
        .checked_mul(3 * size_of::<u64>() as u64)
        .context("Capture index offset overflow")
}

impl CrawlBodySource for PageBodies {
    fn read_body(&self, ordinal: usize) -> Result<crate::context::PeerHtml<'static>> {
        ensure!(ordinal < self.len, "Captured page is missing");
        let record = {
            let mut index = self
                .index
                .lock()
                .map_err(|_| anyhow!("Capture index lock failed"))?;
            index.seek(SeekFrom::Start(body_index_offset(ordinal)?))?;
            let mut fields = [[0; size_of::<u64>()]; 3];
            index.read_exact(fields.as_flattened_mut())?;
            let [offset, stored_bytes, decoded_bytes] = fields.map(u64::from_le_bytes);
            Record {
                offset,
                stored_bytes,
                decoded_bytes: usize::try_from(decoded_bytes)?,
            }
        };
        let size = record
            .decoded_bytes
            .checked_add(4 * super::spooled::BLOCK_BYTES)
            .context("Peer decode size overflow")?;
        let lease = self.budget.acquire("peer body", size)?;
        let mut handle = self
            .file
            .lock()
            .map_err(|_| anyhow!("Temporary captured page file lock failed"))?;
        Ok(crate::context::PeerHtml {
            text: String::from_utf8(read_record(&mut handle, record)?)?.into(),
            _lease: Some(lease),
        })
    }
}

fn write_record(
    file: &mut File,
    encoder: &mut FrameEncoder,
    pending: &mut Vec<u8>,
    offset: u64,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<Record> {
    let decoded_bytes = encoder.write_record(file, pending, write)?;
    let stored_bytes = file.stream_position()? - offset;
    Ok(Record {
        offset,
        stored_bytes,
        decoded_bytes,
    })
}

fn read_record(file: &mut File, record: Record) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(record.offset))?;
    let mut reader = FrameReader::new(file.take(record.stored_bytes))?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(
        record
            .decoded_bytes
            .checked_add(1)
            .context("Capture size overflow")?,
    )?;
    let limit = u64::try_from(record.decoded_bytes)?
        .checked_add(1)
        .context("Overflow in captured page length")?;
    reader.by_ref().take(limit).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() == record.decoded_bytes && reader.into_inner().limit() == 0,
        "Temporary captured page length mismatch"
    );
    Ok(bytes)
}

/// The existing in-memory inputs retain their reference semantics. Disk inputs
/// mount the same shared audit state on each individual reconstructed context.
pub(super) enum AnalysisPages {
    Memory(Vec<Context>),
    Disk(Box<DiskPages>),
}

// List-mode filtering preserves capture order in both partitions. Each
// position maps to one fixed-width ordinal in an anonymous temporary file.
struct Positions {
    file: Mutex<File>,
    len: usize,
}

impl Positions {
    fn new() -> Result<Self> {
        Ok(Self {
            file: Mutex::new(tempfile::tempfile()?),
            len: 0,
        })
    }

    fn push(&mut self, ordinal: usize) -> Result<()> {
        self.file
            .get_mut()
            .map_err(|_| anyhow!("Capture order lock failed"))?
            .write_all(&u64::try_from(ordinal)?.to_le_bytes())?;
        self.len += 1;
        Ok(())
    }

    fn get(&self, index: usize) -> Result<usize> {
        ensure!(index < self.len, "Missing capture position");
        let offset = u64::try_from(index)?
            .checked_mul(8)
            .context("Capture position overflow")?;
        let mut file = self
            .file
            .lock()
            .map_err(|_| anyhow!("Capture order lock failed"))?;
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = [0; 8];
        file.read_exact(&mut bytes)?;
        Ok(usize::try_from(u64::from_le_bytes(bytes))?)
    }
}

pub(super) struct DiskPages {
    spool: Arc<PageSpool>,
    positions: Option<Positions>,
    fetcher: Option<Fetcher>,
    rule_options: Value,
    site_cache: Arc<Mutex<HashMap<String, Value>>>,
    site: Option<PeerInventory>,
}

struct PeerInventory {
    rows: Arc<Vec<Value>>,
    peers: Arc<crate::peers::Peers>,
    links: Arc<CrawlLinksCache>,
    bodies: Arc<CrawlBodies>,
}

impl DiskPages {
    fn new(spool: Arc<PageSpool>, positions: Option<Positions>) -> Self {
        Self {
            spool,
            positions,
            fetcher: None,
            rule_options: Value::Null,
            site_cache: Arc::default(),
            site: None,
        }
    }

    fn len(&self) -> usize {
        self.positions
            .as_ref()
            .map_or_else(|| self.spool.len(), |positions| positions.len)
    }

    fn ordinal(&self, index: usize) -> Result<usize> {
        self.positions
            .as_ref()
            .map_or(Ok(index), |positions| positions.get(index))
    }

    fn read(&self, index: usize) -> Result<Context> {
        let ordinal = self.ordinal(index)?;
        let mut page = self.spool.read(ordinal)?;
        if let Some(fetcher) = self.fetcher.as_ref() {
            page.fetcher = fetcher.clone();
        }
        page.rule_options = self.rule_options.clone();
        page.site_analysis_cache = Arc::clone(&self.site_cache);
        if let Some(site) = &self.site {
            page.site_pages = Arc::clone(&site.rows);
            page.peers = Some(Arc::clone(&site.peers));
            page.crawl_links = Some(Arc::clone(&site.links));
            page.crawl_bodies = Some(Arc::clone(&site.bodies));
            page.crawl_body_ordinal = Some(ordinal);
        }
        Ok(page)
    }
}

impl AnalysisPages {
    pub(super) fn from_spool(spool: PageSpool) -> Self {
        Self::Disk(Box::new(DiskPages::new(Arc::new(spool), None)))
    }

    pub(super) fn bind_budget(&mut self, budget: &mut crate::resource::MemoryBudget) -> Result<()> {
        if let Self::Memory(pages) = self
            && let Some(lease) = pages.first().and_then(|page| page.capture_lease.as_ref())
        {
            budget.share_with(&lease.budget);
        }
        if let Self::Disk(pages) = self {
            budget.share_with(&pages.spool.budget);
        }
        if let Self::Disk(pages) = self {
            Arc::get_mut(&mut pages.spool)
                .context("Capture spool already shared")?
                .budget = budget.clone();
        }
        Ok(())
    }

    pub(super) fn extract_if(
        &mut self,
        mut excluded: impl FnMut(&Context) -> Result<bool>,
    ) -> Result<Self> {
        match self {
            Self::Memory(pages) => {
                let mut rejected = Vec::new();
                for page in std::mem::take(pages) {
                    if excluded(&page)? {
                        rejected.push(page);
                    } else {
                        pages.push(page);
                    }
                }
                Ok(Self::Memory(rejected))
            }
            Self::Disk(pages) => {
                let mut retained = Positions::new()?;
                let mut rejected = Positions::new()?;
                for index in 0..pages.len() {
                    let ordinal = pages.ordinal(index)?;
                    if excluded(&pages.spool.read(ordinal)?)? {
                        rejected.push(ordinal)?;
                    } else {
                        retained.push(ordinal)?;
                    }
                }
                pages.positions = Some(retained);
                Ok(Self::Disk(Box::new(DiskPages::new(
                    Arc::clone(&pages.spool),
                    Some(rejected),
                ))))
            }
        }
    }

    pub(super) fn configure(
        &mut self,
        rule_options: &Value,
        mut fetcher: impl FnMut(Fetcher) -> Result<Fetcher>,
    ) -> Result<()> {
        match self {
            Self::Memory(pages) => {
                let cache = pages
                    .first()
                    .map(|page| Arc::clone(&page.site_analysis_cache))
                    .unwrap_or_default();
                for page in pages {
                    page.rule_options = rule_options.clone();
                    page.site_analysis_cache = Arc::clone(&cache);
                    page.fetcher = fetcher(page.fetcher.clone())?;
                }
            }
            Self::Disk(pages) => {
                pages.rule_options = rule_options.clone();
                pages.fetcher = pages.spool.fetcher.clone().map(fetcher).transpose()?;
            }
        }
        Ok(())
    }

    pub(super) fn attach_site(&mut self, peers: Arc<crate::peers::Peers>) {
        let rows = Arc::new(Vec::new());
        let links = Arc::new(CrawlLinksCache::new(&rows));
        match self {
            Self::Memory(pages) => {
                for p in pages {
                    p.site_pages = rows.clone();
                    p.crawl_links = Some(links.clone());
                    p.peers = Some(peers.clone());
                }
            }
            Self::Disk(pages) => {
                pages.site = Some(PeerInventory {
                    links,
                    peers,
                    bodies: Arc::new(CrawlBodies::new(pages.spool.body_source())),
                    rows,
                });
            }
        }
    }

    pub(super) fn ordinal(&self, index: usize) -> Result<Option<usize>> {
        match self {
            Self::Memory(_) => Ok(None),
            Self::Disk(pages) => pages.ordinal(index).map(Some),
        }
    }

    pub(super) fn filters(&self, index: usize) -> &UrlFilterOptions {
        match self {
            Self::Memory(pages) => &pages[index].url_filter_options,
            Self::Disk(pages) => &pages.spool.filters,
        }
    }

    pub(super) fn release_cached_responses(&self) {
        let fetcher = match self {
            Self::Memory(pages) => pages.first().map(|page| &page.fetcher),
            Self::Disk(pages) => pages.fetcher.as_ref(),
        };
        if let Some(fetcher) = fetcher {
            fetcher.release_cached_responses();
        }
    }

    pub(super) fn with_context_mut<T>(
        &mut self,
        index: usize,
        use_context: impl FnOnce(&mut Context) -> T,
    ) -> Result<T> {
        match self {
            Self::Memory(pages) => Ok(use_context(&mut pages[index])),
            Self::Disk(pages) => Ok(use_context(&mut pages.read(index)?)),
        }
    }
}

impl ContextAccess for AnalysisPages {
    fn len(&self) -> usize {
        match self {
            Self::Memory(pages) => pages.len(),
            Self::Disk(pages) => pages.len(),
        }
    }

    fn url(&self, index: usize) -> Result<String> {
        match self {
            Self::Memory(pages) => Ok(pages[index].url.to_string()),
            Self::Disk(pages) => pages.spool.url(pages.ordinal(index)?),
        }
    }

    fn with_context<T>(&self, index: usize, use_context: impl FnOnce(&Context) -> T) -> Result<T> {
        match self {
            Self::Memory(pages) => Ok(use_context(&pages[index])),
            Self::Disk(pages) => Ok(use_context(&pages.read(index)?)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtered_pages_preserve_capture_ordinals_and_fail_on_missing_positions() -> Result<()> {
        let mut spool = PageSpool::new()?;
        for i in 0..8 {
            spool.append(Context::from_html(
                &format!("https://example.test/{i}"),
                "hello",
            ))?;
        }
        let mut kept = AnalysisPages::from_spool(spool);
        let excluded =
            kept.extract_if(|page| Ok(page.url.path()[1..].parse::<usize>()? % 3 == 1))?;
        for (partition, expected) in [(&kept, &[0, 2, 3, 5, 6][..]), (&excluded, &[1, 4, 7][..])] {
            assert_eq!(partition.len(), expected.len());
            for (index, &ordinal) in expected.iter().enumerate().rev() {
                assert_eq!(partition.ordinal(index)?, Some(ordinal));
                assert_eq!(
                    partition.url(index)?,
                    format!("https://example.test/{ordinal}")
                );
            }
            assert!(partition.ordinal(expected.len()).is_err());
        }
        Ok(())
    }

    #[test]
    fn reads_capture_without_snapshot_privacy_flag() {
        let evidence: Evidence = serde_json::from_value(serde_json::json!({
            "headers": {}, "cwv":"Missing", "coverage":"Missing",
            "probes":"Missing", "render_diagnostics":"Missing"
        }))
        .unwrap();
        assert!(!evidence.private_snapshot);
    }

    #[test]
    fn captured_page_preserves_render_evidence_and_body_identity() {
        let html = format!(
            "<title>Original</title><p>{}</p><a href='/section'>A link</a><img src='/image.jpg' alt='Cover'>",
            "محتوای کُدشده ".repeat(128)
        );
        let mut original = Context::from_html("https://example.test/", &html);
        let metric = f64::from_bits(0x3ff3_a2e7_15db_2a99);
        original.response_time_ms = metric;
        original.rendered_html = Some("<title>Rendered</title>".into());
        original.cwv = Some(json!({"lcpMs":metric}));
        original.coverage = Some(Value::Null);
        original.probes = None;
        original.crawl_rendered_links = Some(vec![LinkInfo {
            href: "https://example.test/rendered".into(),
            text: "Rendered only".into(),
            is_internal: true,
            is_no_follow: false,
            in_chrome: false,
        }]);
        original.robots_txt = Some("User-agent: *".into());
        original.robots_response_status = Some(200);
        original.collect_tls = true;
        original.now = Some(123_456);
        original
            .headers
            .insert("content-type".into(), "text/html".into());
        let inventory = crate::sitemap::share_inventory(crate::sitemap::SitemapResult::default());
        apply_inventory(&mut original, &inventory);
        let urls = Arc::clone(&original.sitemap_urls);

        let mut spool = PageSpool::new().unwrap();
        let ordinal = spool.append(original).unwrap();
        assert_eq!(spool.len(), 1);
        let body = spool.body_source();
        let restored = spool.read(ordinal).unwrap();
        assert_eq!(restored.html, html);
        assert_eq!(restored.document_title().as_deref(), Some("Original"));
        assert_eq!(
            restored.rendered_html.as_deref(),
            Some("<title>Rendered</title>")
        );
        assert_eq!(restored.links[0].href, "https://example.test/section");
        assert_eq!(restored.images[0].alt, "Cover");
        assert_eq!(
            restored.cwv.unwrap()["lcpMs"].as_f64().unwrap().to_bits(),
            metric.to_bits()
        );
        assert_eq!(restored.response_time_ms.to_bits(), metric.to_bits());
        assert_eq!(restored.coverage, Some(Value::Null));
        assert_eq!(restored.probes, None);
        assert_eq!(restored.robots_response_status, Some(200));
        assert!(restored.collect_tls);
        assert_eq!(restored.now, Some(123_456));
        assert!(Arc::ptr_eq(&urls, &restored.sitemap_urls));

        drop(spool);
        assert_eq!(&*body.read_body(ordinal).unwrap(), html);
    }

    #[test]
    fn capture_metadata_follows_context_checkpoint_and_observation() -> Result<()> {
        let mut spool = PageSpool::new()?;
        let budget = crate::resource::MemoryBudget::new(false, crate::resource::MIN_BYTES)?;
        spool.budget = budget.clone();
        let mut original = Context::from_html("https://example.test/", "hello");
        original.sitemap_content = Some("x".repeat(512 * 1024).into());
        original.redirect_chain = vec![json!({"status":301}), json!({"status":200})];
        let id = spool.append(original)?;
        let room = budget.available();
        let cost = {
            let (_lease, page) = spool.entry(id)?;
            let (url, observation) = page.snapshot_observation();
            assert_eq!(url.as_str(), "https://example.test/");
            assert_eq!(observation["redirectChain"][1]["status"], 200);
            room - budget.available()
        };
        assert!(cost >= 512 * 1024 * 6);
        {
            let (_lease, saved) = spool.checkpoint(id, 3)?;
            assert_eq!(saved["depth"], 3);
            assert_eq!(budget.available(), room - cost);
        }
        let restored = spool.read(id)?;
        assert_eq!(restored.sitemap_content.as_ref().unwrap().len(), 512 * 1024);
        assert!(budget.available() <= room - cost - 4 * BLOCK_BYTES);
        drop(restored);
        assert_eq!(budget.available(), room);

        // A rejected growth must also release the initial metadata reservation.
        let pressure = budget.acquire("pressure", room - cost)?;
        let error = spool.read(id).err().unwrap();
        assert!(
            error
                .to_string()
                .contains("resource-exhausted: capture decode")
        );
        assert_eq!(budget.available(), cost);
        drop(pressure);
        assert_eq!(budget.available(), room);
        Ok(())
    }

    #[test]
    fn capture_metadata_admission_precedes_deserialization() -> Result<()> {
        let mut spool = PageSpool::new()?;
        spool.budget = crate::resource::MemoryBudget::new(false, crate::resource::MIN_BYTES)?;
        let mut page = Context::from_html("https://example.test/", "hello");
        page.sitemap_entries = Arc::new(vec![json!({"loc":"a"}); 4096]);
        let id = spool.append(page)?;
        let room = spool.budget.available();
        // Keep the recorded structure cost but make any attempted decode fail.
        spool
            .index
            .get_mut()
            .unwrap()
            .execute("UPDATE captures SET data=x'ff'", [])?;
        let pressure = spool.budget.acquire("pressure", room - 1024 * 1024)?;
        for error in [
            spool.read(id).err().unwrap(),
            spool.checkpoint(id, 0).err().unwrap(),
        ] {
            assert!(
                error
                    .to_string()
                    .contains("resource-exhausted: capture metadata")
            );
        }
        drop(pressure);
        assert!(spool.read(id).err().unwrap().is::<serde_json::Error>());
        assert_eq!(spool.budget.available(), room);
        Ok(())
    }

    #[test]
    fn replay_uses_only_the_last_successfully_indexed_end() -> Result<()> {
        let mut original = PageSpool::new()?;
        let page = Context::from_html("https://example.test/", "hello");
        let fetcher = page.fetcher.clone();
        original.append(page)?;
        let (_lease, saved) = original.checkpoint(0, 0)?;
        let file = original.file.lock().unwrap().try_clone()?;
        let end = file.metadata()?.len();
        file.set_len(end + 42)?;
        let mut replay = PageSpool::new()?;
        replay.budget = crate::resource::MemoryBudget::new(false, crate::resource::MIN_BYTES)?;
        replay.attach_capture(file, 1);
        let mut bad = saved.clone();
        bad["evidence"]["stored_bytes"] = json!(u64::MAX);
        assert!(
            replay
                .restore_capture(bad, &fetcher, &Default::default())
                .is_err()
        );
        assert!(replay.is_empty());
        replay.restore_capture(saved.clone(), &fetcher, &Default::default())?;
        assert!(
            replay
                .restore_capture(saved, &fetcher, &Default::default())
                .is_err()
        );
        let pressure = replay
            .budget
            .acquire("pressure", replay.budget.available())?;
        replay.finish_replay()?;
        drop(pressure);
        assert_eq!(replay.file.lock().unwrap().metadata()?.len(), end);
        assert_eq!(replay.read(0)?.html, "hello");
        replay.file.lock().unwrap().set_len(end - 1)?;
        assert!(replay.finish_replay().is_err());
        Ok(())
    }

    #[test]
    fn captured_page_reader_rejects_truncated_record_without_affecting_other_pages() {
        let mut spool = PageSpool::new().unwrap();
        let first = spool
            .append(Context::from_html(
                "https://example.test/first",
                "<p>First</p>",
            ))
            .unwrap();
        let second = spool
            .append(Context::from_html(
                "https://example.test/second",
                "<p>Second</p>",
            ))
            .unwrap();
        let damaged = spool.entry(second).unwrap().1.evidence;
        spool
            .file
            .lock()
            .unwrap()
            .set_len(damaged.offset + damaged.stored_bytes - 1)
            .unwrap();
        assert!(spool.read(second).is_err());
        assert_eq!(spool.read(first).unwrap().html, "<p>First</p>");
    }
}
