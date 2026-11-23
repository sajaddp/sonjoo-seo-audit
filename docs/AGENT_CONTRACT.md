# Shared implementation contract

Use reference source AND tests in ../reference at pinned f43ba12. This document is an integration seam, not upstream behavior. Do not modify Cargo.toml, lib.rs, context.rs, main.rs or another agent's files. Write your own module src/rules/groupN.rs and own tests.

Rules API: `pub fn run(ctx: &crate::context::Context) -> Vec<serde_json::Value>`.
Helpers in `crate::rules`: `pass(id, message, details: Value)`, `warn(...)`, `fail(...)`, `not_measured(id,message,details:Value,reason:&str)` all return Value. `details: Value::Null` means omit details. Pass any `impl Into<String>` for message. No generic fake pass defaults: missing inputs => genuine not-measured; identify implementation gaps with reason `unsupported` and name them explicitly. Aim to implement every owned upstream rule with exact messages/details/thresholds. The integrator injects rule metadata, weights and advisory marks using reference/rules.json.

Context public fields:
- `url: url::Url`, `html: String`, `document: scraper::Html`, `headers: HashMap<String,String>` (lowercase keys), `status: u16`, `response_time_ms: f64`
- `links: Vec<LinkInfo>`: href:String (resolved absolute), text:String, is_internal:bool, is_no_follow:bool, in_chrome:bool
- `images: Vec<ImageInfo>`: src:String, alt:String, has_alt:bool, width:Option<String>, height:Option<String>, is_lazy_loaded:bool
- `robots_txt: Option<String>`, `sitemap_content: Option<String>`, `sitemap_urls: Vec<String>`, `redirect_chain: Vec<Value>` (url/statusCode), `site_pages: Vec<Value>` (url/title/html/statusCode), `rendered_html: Option<String>` (none in initial phase), `cwv: Option<Value>`
- `fetch_url(&self, url:&str) -> anyhow::Result<FetchedPage>` (blocking, timeout bounded/cache); FetchedPage fields `url:Url, html:String, headers:HashMap<String,String>, status:u16, response_time_ms:f64, redirect_chain:Vec<Value>`
Context methods: `select(&self, selector:&str)->Vec<scraper::ElementRef<'_>>`, `text(&self, selector:&str)->String` (first element text trimmed), `attr(&self,selector:&str,name:&str)->Option<String>` (first match), `count(&self,selector:&str)->usize`, `body_text(&self)->String`, `main_text(&self)->String` (main/article/[role=main] else body excluding script/style/nav/header/footer/aside/noscript), `header(&self,name:&str)->Option<&str>`, `resolve(&self,href:&str)->Option<Url>`.
Create test Context using `Context::from_html("https://example.com/page", html)`.
Agent 5 reports API: src/reports.rs `pub fn render(result:&Value, format:&str)->anyhow::Result<String>`; supports console/json/html/markdown/llm, escape untrusted input. Reuse upstream UI source and build into web/dist (with package.json etc) rather than inventing visual design. Work with integrator on API shape.
