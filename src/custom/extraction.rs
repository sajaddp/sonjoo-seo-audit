//! Bounded extraction from audit HTML already collected by Sonjoo.
use super::{CompiledSelector, clean_value, compile_selector, selector_syntax_problem};
use crate::context::Context;
use anyhow::{Result, anyhow, bail, ensure};
use rquickjs::{Context as JsContext, Function, Object, Runtime};
use rusty_xml_tree::{NodeId, NodeKind, ParseSettings, XmlDoc};
use rusty_xml_xpath::{
    XPathError, XPathObject, XmlXPathContext, xml_xpath_cast_to_string, xml_xpath_eval_with,
};
use scraper::{ElementRef, Html, Node, Selector, selector::ToCss};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(crate) const MAX_EXTRACTION_INPUT_BYTES: usize = 2 * 1024 * 1024;
pub(crate) const MAX_EXTRACTION_RULES: usize = 100;
const MAX_NAME_CHARS: usize = 100;
const MAX_EXPRESSION_BYTES: usize = 1024;
const MAX_DOM_NODES: usize = 25_000;
const MAX_DOM_DEPTH: usize = 128;
const MAX_CSS_WALKS_PER_NODE: usize = 500_000;
const DEFAULT_MATCHES: usize = 20;
const MAX_MATCHES: usize = 100;
const MAX_VALUE_BYTES: usize = 2048;
const MAX_RESULT_BYTES: usize = 4096;
const MAX_AUDIT_BYTES: usize = 16 * 1024 * 1024;
const MIN_VALUE_CHARGE: usize = 8;
const RULE_TIME: Duration = Duration::from_millis(50);
const PAGE_TIME: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Source {
    #[default]
    Original,
    Rendered,
}

#[derive(Clone, Debug)]
enum Output {
    Text,
    Attribute(String),
    Html,
    Json,
}

#[derive(Clone, Debug)]
enum Expression {
    Javascript(String),
    Css(CompiledSelector, CssWork),
    XPath(String),
    Json { linked: bool, path: Vec<String> },
    Regex { pattern: String, group: usize },
}

#[derive(Clone, Debug)]
pub(super) struct ExtractionRule {
    pub(super) name: String,
    source: Source,
    output: Output,
    max_matches: usize,
    expression: Expression,
}

impl ExtractionRule {
    pub(super) fn compile(entry: &Value) -> Result<Self> {
        let fields = entry
            .as_object()
            .ok_or_else(|| anyhow!("Extraction rule must be an object."))?;
        ensure!(
            fields
                .keys()
                .all(|key| super::EXTRACT_KEYS.contains(&key.as_str())),
            "Extraction rule contains an unknown field."
        );
        let name = string(entry, "name")?.unwrap_or_default().trim();
        ensure!(
            valid_name(name),
            "Enter a rule name of up to {MAX_NAME_CHARS} characters without control characters."
        );
        let method = string(entry, "method")?.unwrap_or("css");
        let source = match string(entry, "source")?.unwrap_or("original") {
            "original" => Source::Original,
            "rendered" => Source::Rendered,
            _ => bail!("Source must be original or rendered."),
        };
        let attribute = string(entry, "attribute")?.unwrap_or_default().trim();
        let output = match string(entry, "output")?.unwrap_or(if attribute.is_empty() {
            "text"
        } else {
            "attribute"
        }) {
            "text" => Output::Text,
            "html" => Output::Html,
            "attribute" => {
                ensure!(
                    !attribute.is_empty()
                        && attribute.len() <= 128
                        && !attribute
                            .chars()
                            .any(|c| c.is_whitespace() || c.is_control()),
                    "Enter an attribute name of up to 128 bytes."
                );
                Output::Attribute(attribute.to_ascii_lowercase())
            }
            "json" if matches!(method, "json" | "json-ld") => Output::Json,
            _ => bail!(
                "Choose text, attribute or HTML for markup, or text or JSON for structured data."
            ),
        };
        ensure!(
            matches!(output, Output::Attribute(_)) || attribute.is_empty(),
            "An attribute name requires attribute output."
        );
        let multiple = match fields.get("multiple") {
            Some(value) => value
                .as_bool()
                .ok_or_else(|| anyhow!("Multiple must be true or false."))?,
            None => false,
        };
        let max_matches = match fields.get("max_matches") {
            Some(value) => value
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .filter(|n| multiple && (2..=MAX_MATCHES).contains(n))
                .ok_or_else(|| {
                    anyhow!("Use max_matches from 2 to {MAX_MATCHES} with multiple enabled.")
                })?,
            None if multiple => DEFAULT_MATCHES,
            None => 1,
        };
        ensure!(
            !fields.contains_key("selector")
                || method == "css" && !fields.contains_key("expression"),
            "Use selector only as a CSS expression."
        );
        let expression = string(entry, "expression")?
            .or(string(entry, "selector")?)
            .unwrap_or_default();
        ensure!(
            !expression.trim().is_empty() && expression.len() <= MAX_EXPRESSION_BYTES,
            "Enter an expression of up to {MAX_EXPRESSION_BYTES} bytes."
        );
        if method != "regex" {
            ensure!(
                !fields.contains_key("group"),
                "Capture groups are available for regular expressions."
            );
        }
        let expression = match method {
            "css" => {
                if let Some(message) = selector_syntax_problem(expression) {
                    bail!("selector \"{expression}\" is not valid CSS: {message}");
                }
                ensure!(
                    expression
                        .chars()
                        .filter(|c| matches!(c, '(' | '[' | '>' | '~' | '+' | ','))
                        .take(65)
                        .count()
                        <= 64,
                    "CSS selector is too complex."
                );
                let selector = compile_selector(expression).map_err(|error| {
                    anyhow!("selector \"{expression}\" is not valid CSS: {error}")
                })?;
                let work = CssWork::new(&selector.base);
                Expression::Css(selector, work)
            }
            "xpath" => {
                let doc = XmlDoc::xml_new_doc(None);
                xpath_result(expression, &doc, Instant::now() + RULE_TIME).map_err(|error| {
                    if matches!(
                        error.downcast_ref::<XPathError>(),
                        Some(XPathError::Interrupted)
                    ) {
                        error
                    } else {
                        anyhow!("Invalid XPath expression: {error}")
                    }
                })?;
                Expression::XPath(expression.to_owned())
            }
            "regex" => {
                ensure!(
                    matches!(output, Output::Text),
                    "Regular expressions return text captures."
                );
                let group = match fields.get("group") {
                    Some(value) => value
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or_else(|| anyhow!("Enter a nonnegative capture group number."))?,
                    None => 0,
                };
                let (_runtime, context) = super::js_runtime()?;
                let count = context.with(|ctx| -> Result<usize> {
                    ctx.globals().set("pattern", expression)?;
                    ctx.eval::<usize, _>("new RegExp(pattern); new RegExp('(?:' + pattern + ')|').exec('').length - 1")
                        .map_err(|error| {
                            let message = ctx.catch().as_exception().and_then(|e| e.message()).unwrap_or_else(|| error.to_string());
                            anyhow!("Invalid regular expression: {message}")
                        })
                })?;
                ensure!(
                    group <= count,
                    "Capture group {group} does not exist in this expression."
                );
                Expression::Regex {
                    pattern: expression.to_owned(),
                    group,
                }
            }
            "javascript" => {
                ensure!(
                    matches!(output, Output::Text),
                    "JavaScript returns text values."
                );
                let (_runtime, context) = super::js_runtime()?;
                context.with(|ctx| compile_script(&ctx, expression).map(drop))?;
                Expression::Javascript(expression.to_owned())
            }
            "json" | "json-ld" => {
                ensure!(
                    matches!(output, Output::Text | Output::Json),
                    "Structured data returns text or JSON."
                );
                let pointer = expression
                    .strip_prefix('/')
                    .ok_or_else(|| anyhow!("Start the JSON path with /."))?;
                let mut path = Vec::new();
                for token in pointer.split('/') {
                    ensure!(path.len() < 32, "Use at most 32 JSON path segments.");
                    ensure!(
                        token.split('~').skip(1).all(|s| s.starts_with(['0', '1'])),
                        "Escape ~ as ~0 and / as ~1 in JSON paths."
                    );
                    path.push(format!("/{token}"));
                }
                Expression::Json {
                    linked: method == "json-ld",
                    path,
                }
            }
            _ => bail!("Method must be css, xpath, regex, json, json-ld or javascript."),
        };
        Ok(Self {
            name: name.to_owned(),
            source,
            output,
            max_matches,
            expression,
        })
    }

    fn observation(&self, status: Status, message: Option<&str>, values: &Values) -> Value {
        json!(Observation {
            name: &self.name,
            source: self.source,
            status,
            message,
            values: &values.items,
            truncated: values.truncated
        })
    }

    fn execute(
        &self,
        input: Option<&mut PageInput<'_>>,
        regex: &mut Option<RegexEngine>,
        remaining: &mut usize,
        deadline: Instant,
    ) -> Value {
        let mut values = Values::new(self.max_matches, *remaining);
        let Some(input) = input else {
            return self.observation(Status::Unavailable, None, &values);
        };
        if input.html.len() > MAX_EXTRACTION_INPUT_BYTES {
            return self.observation(
                Status::Failed,
                Some("The HTML exceeds the 2 MiB extraction input limit."),
                &values,
            );
        }
        if *remaining < MIN_VALUE_CHARGE {
            return self.observation(
                Status::Failed,
                Some("The audit reached its 16 MiB extraction value limit."),
                &values,
            );
        }
        let deadline = deadline.min(Instant::now() + RULE_TIME);
        let evaluated = self.execute_inner(input, regex, &mut values, deadline);
        if let Err(error) = evaluated.and_then(|_| check_time(deadline)) {
            return self.observation(Status::Failed, Some(&error.to_string()), &Values::default());
        }
        *remaining = remaining.saturating_sub(values.used);
        let status = if values.items.is_empty() {
            Status::Missing
        } else {
            Status::Matched
        };
        let limit = values.truncated.then(|| {
            format!("Output limited to {} matches, {MAX_VALUE_BYTES} bytes per value and {} charged bytes per result.",
                values.max_count, values.max_bytes)
        });
        self.observation(status, limit.as_deref(), &values)
    }

    fn execute_inner(
        &self,
        input: &mut PageInput<'_>,
        regex: &mut Option<RegexEngine>,
        values: &mut Values,
        deadline: Instant,
    ) -> Result<()> {
        check_time(deadline)?;
        match &self.expression {
            Expression::Javascript(body) => run_script(body, input.html, values, deadline)?,
            Expression::Css(selector, work) => {
                let document = input.document(deadline)?;
                ensure!(
                    input.dom_bounds.is_some_and(|bounds| work.within(bounds)),
                    "The CSS selector is too complex for this document."
                );
                if selector.pseudos.is_empty() {
                    for (n, element) in document
                        .tree
                        .root()
                        .descendants()
                        .filter_map(ElementRef::wrap)
                        .enumerate()
                    {
                        if n.is_multiple_of(32) {
                            check_time(deadline)?;
                        }
                        if selector.base.matches(&element) {
                            self.store_element(element, values);
                            if values.finished() {
                                break;
                            }
                        }
                    }
                } else {
                    for element in super::select_compiled(document, selector, Some(deadline))? {
                        self.store_element(element, values);
                        if values.finished() {
                            break;
                        }
                    }
                }
            }
            Expression::XPath(expression) => {
                let dom = input.xpath(deadline)?;
                let context = XmlXPathContext::xml_xpath_new_context(&dom.document);
                match xpath_result(expression, &dom.document, deadline)? {
                    XPathObject::NodeSet(nodes) => {
                        for id in nodes {
                            check_time(deadline)?;
                            if let Some(element) = dom.elements.get(&id) {
                                self.store_element(*element, values);
                            } else if matches!(self.output, Output::Text) {
                                values.store(clean_value(&dom.document.xml_node_get_content(id)));
                            }
                            if values.finished() {
                                break;
                            }
                        }
                    }
                    scalar if matches!(self.output, Output::Text) => {
                        values.store(clean_value(&xml_xpath_cast_to_string(&scalar, &context)))
                    }
                    _ => bail!("XPath must select nodes for attribute or HTML output."),
                }
            }
            Expression::Json { linked, path } => {
                for root in input.scripts(*linked, deadline)? {
                    self.read_path(root, path, values, deadline)?;
                    if values.finished() {
                        break;
                    }
                }
            }
            Expression::Regex { pattern, group } => {
                if regex.is_none() {
                    *regex = Some(RegexEngine::new(deadline)?);
                }
                let engine = regex
                    .as_ref()
                    .ok_or_else(|| anyhow!("Regular expression engine is unavailable."))?;
                engine.apply(pattern, *group, input.html, values, deadline)?;
            }
        }
        Ok(())
    }

    fn read_path(
        &self,
        node: &Value,
        path: &[String],
        values: &mut Values,
        deadline: Instant,
    ) -> Result<()> {
        check_time(deadline)?;
        let Some((segment, rest)) = path.split_first() else {
            match (node, &self.output) {
                (Value::String(s), Output::Text) => values.store(s.clone()),
                _ => values.store(node.to_string()),
            }
            return Ok(());
        };
        if segment == "/*"
            && let Some(items) = node.as_array()
        {
            for item in items {
                self.read_path(item, rest, values, deadline)?;
                if values.finished() {
                    break;
                }
            }
        } else if let Some(item) = node.pointer(segment) {
            self.read_path(item, rest, values, deadline)?;
        }
        Ok(())
    }

    fn store_element(&self, element: ElementRef<'_>, values: &mut Values) {
        let output = match &self.output {
            Output::Text => Some(clean_value(&element.text().collect::<String>())),
            Output::Attribute(name) => element.value().attr(name).map(str::to_owned),
            Output::Html => Some(element.html()),
            Output::Json => unreachable!("JSON output requires a structured data path"),
        };
        if let Some(output) = output {
            values.store(output);
        }
    }
}

fn string<'a>(entry: &'a Value, field: &str) -> Result<Option<&'a str>> {
    entry
        .get(field)
        .map(|value| {
            value
                .as_str()
                .ok_or_else(|| anyhow!("{field} must be a string."))
        })
        .transpose()
}

fn check_time(deadline: Instant) -> Result<()> {
    ensure!(
        Instant::now() < deadline,
        "Extraction exceeded the time limit."
    );
    Ok(())
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().take(MAX_NAME_CHARS + 1).count() <= MAX_NAME_CHARS
        && !name.chars().any(char::is_control)
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Matched,
    Missing,
    Failed,
    Unavailable,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Observation<'a> {
    name: &'a str,
    source: Source,
    status: Status,
    values: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'a str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    truncated: bool,
}

#[derive(Default)]
struct Values {
    items: Vec<String>,
    used: usize,
    max_count: usize,
    max_bytes: usize,
    truncated: bool,
    stopped: bool,
}

impl Values {
    fn new(max_count: usize, remaining: usize) -> Self {
        Self {
            max_count,
            max_bytes: remaining.min(MAX_RESULT_BYTES),
            ..Self::default()
        }
    }

    fn store(&mut self, mut value: String) {
        let available = (self.max_bytes - self.used).min(MAX_VALUE_BYTES);
        let at_limit = self.items.len() >= self.max_count;
        self.truncated |= value.len() > available || at_limit;
        if at_limit || available < MIN_VALUE_CHARGE {
            self.stopped = true;
            self.truncated = true;
            return;
        }
        value.truncate(value.floor_char_boundary(available.min(value.len())));
        self.used += value.len().max(MIN_VALUE_CHARGE);
        self.items.push(value);
    }

    fn finished(&self) -> bool {
        self.stopped || self.max_count == 1 && !self.items.is_empty()
    }
}

struct PageInput<'a> {
    html: &'a str,
    document: std::result::Result<Option<&'a Html>, &'static str>,
    dom_bounds: Option<DomBounds>,
    xpath: Option<XPathDom<'a>>,
    scripts: [Option<Result<Vec<Value>>>; 2],
}

impl<'a> PageInput<'a> {
    fn new(html: &'a str, document: std::result::Result<Option<&'a Html>, &'static str>) -> Self {
        Self {
            html,
            document,
            dom_bounds: None,
            xpath: None,
            scripts: [None, None],
        }
    }

    fn document(&mut self, deadline: Instant) -> Result<&'a Html> {
        let document = self
            .document
            .map_err(|message| anyhow!(message))?
            .ok_or_else(|| anyhow!("The HTML tree is unavailable."))?;
        if self.dom_bounds.is_none() {
            let mut bounds = DomBounds::default();
            for (index, node) in document.tree.nodes().enumerate() {
                ensure!(
                    index < MAX_DOM_NODES,
                    "The HTML document exceeds the 25,000-node extraction limit."
                );
                if index.is_multiple_of(64) {
                    check_time(deadline)?;
                }
                let depth = node.ancestors().take(MAX_DOM_DEPTH + 1).count();
                ensure!(
                    depth <= MAX_DOM_DEPTH,
                    "The HTML document exceeds the extraction depth limit of 128."
                );
                bounds.nodes = index + 1;
                bounds.depth = bounds.depth.max(depth);
                bounds.siblings = bounds.siblings.max(node.children().count());
            }
            self.dom_bounds = Some(bounds);
        }
        Ok(document)
    }

    // Cache both valid data and parse errors. Never normalize script text as visible HTML.
    fn scripts(&mut self, linked: bool, deadline: Instant) -> Result<&[Value]> {
        let doc = self.document(deadline)?;
        let mime = if linked {
            "application/ld+json"
        } else {
            "application/json"
        };
        let data = self.scripts[usize::from(linked)].get_or_insert_with(|| {
            let mut parsed = Vec::new();
            let mut bytes = 0;
            for element in doc.tree.root().descendants().filter_map(ElementRef::wrap) {
                check_time(deadline)?;
                if element.value().name() != "script"
                    || !element.value().attr("type").is_some_and(|s| {
                        s.split(';')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .eq_ignore_ascii_case(mime)
                    })
                {
                    continue;
                }
                let raw = element.text().collect::<String>();
                bytes += raw.len();
                ensure!(
                    bytes <= 256 * 1024 && parsed.len() < 128,
                    "{mime} exceeds 128 blocks or 256 KiB."
                );
                parsed.push(serde_json::from_str(&raw).map_err(|error| {
                    anyhow!(
                        "Invalid {mime} at line {}, column {}.",
                        error.line(),
                        error.column()
                    )
                })?);
            }
            Ok(parsed)
        });
        data.as_deref().map_err(|error| anyhow!("{error}"))
    }

    fn xpath(&mut self, deadline: Instant) -> Result<&XPathDom<'a>> {
        if self.xpath.is_none() {
            self.xpath = Some(XPathDom::new(self.document(deadline)?, deadline)?);
        }
        self.xpath
            .as_ref()
            .ok_or_else(|| anyhow!("The XPath document is unavailable."))
    }
}

#[derive(Clone, Copy, Default)]
struct DomBounds {
    nodes: usize,
    depth: usize,
    siblings: usize,
}

#[derive(Clone, Copy, Debug, Default)]
struct CssWork {
    descendants: u32,
    siblings: u32,
    relative: bool,
}

impl CssWork {
    fn new(selector: &Selector) -> Self {
        let canonical = selector.to_css_string();
        let mut work = Self {
            relative: canonical.contains(":has("),
            ..Self::default()
        };
        let mut quote = None;
        let mut attribute = false;
        let mut escaped = false;
        let mut previous = '(';
        let mut space = false;
        for character in canonical.chars() {
            if escaped {
                escaped = false;
                continue;
            }
            if character == '\\' {
                escaped = true;
                continue;
            }
            if let Some(delimiter) = quote {
                if character == delimiter {
                    quote = None;
                }
                continue;
            }
            if matches!(character, '\'' | '"') {
                quote = Some(character);
                continue;
            }
            if attribute {
                if character == ']' {
                    attribute = false;
                    previous = ']';
                }
                continue;
            }
            if character.is_whitespace() {
                space = true;
                continue;
            }
            if space
                && !matches!(previous, '>' | '~' | '+' | ',' | '(')
                && !matches!(character, '>' | '~' | '+' | ',' | ')')
            {
                work.descendants += 1;
            }
            work.siblings += u32::from(character == '~');
            attribute = character == '[';
            previous = character;
            space = false;
        }
        work
    }

    fn within(self, bounds: DomBounds) -> bool {
        // The selector implementation cannot yield halfway through one
        // match. Bound backtracking work before starting it on this tree.
        bounds
            .depth
            .max(1)
            .saturating_pow(self.descendants)
            .saturating_mul(bounds.siblings.max(1).saturating_pow(self.siblings))
            .saturating_mul(if self.relative { bounds.nodes } else { 1 })
            <= MAX_CSS_WALKS_PER_NODE
    }
}

fn parse_document(
    html: Option<&str>,
    needs_dom: bool,
    deadline: Instant,
) -> std::result::Result<Option<Html>, &'static str> {
    let Some(html) = html.filter(|html| needs_dom && html.len() <= MAX_EXTRACTION_INPUT_BYTES)
    else {
        return Ok(None);
    };
    if html
        .as_bytes()
        .iter()
        .filter(|&&byte| byte == b'<')
        .take(MAX_DOM_NODES + 1)
        .count()
        > MAX_DOM_NODES
    {
        return Err("The HTML contains too much markup for the extraction node limit.");
    }
    if Instant::now() >= deadline {
        return Err("Extraction exceeded the time limit.");
    }
    let document = Html::parse_document(html);
    if Instant::now() >= deadline {
        return Err("Extraction exceeded the time limit.");
    }
    Ok(Some(document))
}

struct XPathDom<'a> {
    document: XmlDoc,
    elements: HashMap<NodeId, ElementRef<'a>>,
}

impl<'a> XPathDom<'a> {
    fn new(html: &'a Html, deadline: Instant) -> Result<Self> {
        let mut document = XmlDoc::xml_new_doc(None);
        let mut elements = HashMap::new();
        let root = html.tree.root();
        let mut mapped = HashMap::from([(root.id(), NodeId::DOCUMENT)]);
        for (index, node) in root.descendants().enumerate().skip(1) {
            if index.is_multiple_of(32) {
                check_time(deadline)?;
            }
            let Some(parent) = node
                .parent()
                .and_then(|parent| mapped.get(&parent.id()).copied())
            else {
                continue;
            };
            let id = match node.value() {
                Node::Element(element) => {
                    let id = document.xml_new_node(None, element.name());
                    for (name, value) in element.attrs() {
                        ensure!(
                            document.len() < MAX_DOM_NODES,
                            "The HTML document exceeds the 25,000-node extraction limit."
                        );
                        document.add_attr(id, name, None, value);
                    }
                    if let Some(element) = ElementRef::wrap(node) {
                        elements.insert(id, element);
                    }
                    id
                }
                Node::Text(text) => {
                    let id = document.alloc_unnamed(NodeKind::Text);
                    document.xml_node_set_content(id, text);
                    id
                }
                Node::Comment(comment) => {
                    let id = document.alloc_unnamed(NodeKind::Comment);
                    document.xml_node_set_content(id, comment);
                    id
                }
                _ => continue,
            };
            ensure!(
                document.len() <= MAX_DOM_NODES,
                "The HTML document exceeds the 25,000-node extraction limit."
            );
            document.xml_add_child(parent, id);
            mapped.insert(node.id(), id);
        }
        Ok(Self { document, elements })
    }
}

fn xpath_result(expression: &str, doc: &XmlDoc, deadline: Instant) -> Result<XPathObject> {
    let mut context = XmlXPathContext::xml_xpath_new_context(doc);
    context.set_op_limit(250_000);
    let interrupted = || Instant::now() >= deadline;
    xml_xpath_eval_with(
        expression,
        &context,
        &ParseSettings::new().with_interrupt(&interrupted),
    )
    .map_err(|error| match error {
        XPathError::Interrupted => anyhow!(error).context("Extraction exceeded the time limit."),
        other => anyhow!(other),
    })
}

// Pass the body to Function as data. Validation compiles but never invokes it.
fn compile_script<'js>(ctx: &rquickjs::Ctx<'js>, body: &str) -> Result<Function<'js>> {
    let constructor: Function = ctx.globals().get("Function")?;
    constructor
        .call(("html", format!("\"use strict\";\n{body}")))
        .map_err(|_| anyhow!("Invalid JavaScript function body or compilation limit exceeded."))
}

// Never share a realm with a page, a regex, another rule or a later URL.
// No host bindings, module loader or async job pump. Do not stringify exceptions.
fn run_script(body: &str, html: &str, values: &mut Values, deadline: Instant) -> Result<()> {
    let runtime = super::limited_runtime()?;
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = JsContext::full(&runtime)?;
    context.with(|ctx| -> Result<()> {
        let function = compile_script(&ctx, body)?;
        let result: rquickjs::Value = function
            .call((html,))
            .map_err(|_| anyhow!("JavaScript failed or reached its execution limit."))?;
        if let Some(array) = result.as_array() {
            let count: u32 = array.as_object().get("length")?;
            for i in 0..count {
                check_time(deadline)?;
                values.store(
                    array
                        .get(i as usize)
                        .map_err(|_| anyhow!("Return only strings in a JavaScript array."))?,
                );
                if values.finished() {
                    break;
                }
            }
        } else if let Some(value) = result.as_string() {
            values.store(value.to_string()?);
        } else {
            ensure!(
                result.is_null() || result.is_undefined(),
                "Return a string, string array or null."
            );
        }
        Ok(())
    })
}

// Compile once per runtime. Keep the subject local to each call, including on interruption.
const REGEX_EXTRACT: &str = r#"
const patterns = new Map();
function extract(pattern, group, subject, maxCount, maxChars) {
    let re = patterns.get(pattern);
    if (!re) {
        re = new RegExp(pattern, 'g');
        patterns.set(pattern, re);
    }
    re.lastIndex = 0;
    const values = [];
    let match;
    let truncated = false;
    while ((match = re.exec(subject)) !== null) {
        const value = match[group];
        if (value !== undefined) {
            if (values.length === maxCount) { truncated = true; break; }
            let length = Math.min(value.length, maxChars);
            if (length < value.length) {
                truncated = true;
                const code = value.charCodeAt(length - 1);
                if (code >= 0xd800 && code <= 0xdbff) length -= 1;
            }
            values.push(value.slice(0, length));
            if (maxCount === 1) break;
        }
        if (match[0].length === 0) re.lastIndex += 1;
    }
    return { values, truncated };
}"#;

struct RegexEngine {
    // Keep the runtime alive while its context and compiled RegExp cache are used.
    _runtime: Runtime,
    context: JsContext,
    deadline: Arc<Mutex<Instant>>,
}

impl RegexEngine {
    fn new(deadline: Instant) -> Result<Self> {
        let runtime = super::limited_runtime()?;
        let deadline = Arc::new(Mutex::new(deadline));
        let limit = Arc::clone(&deadline);
        runtime.set_interrupt_handler(Some(Box::new(move || {
            limit
                .lock()
                .is_ok_and(|deadline| Instant::now() >= *deadline)
        })));
        let context = JsContext::full(&runtime)?;
        context.with(|ctx| ctx.eval::<(), _>(REGEX_EXTRACT))?;
        Ok(Self {
            _runtime: runtime,
            context,
            deadline,
        })
    }

    fn apply(
        &self,
        pattern: &str,
        group: usize,
        subject: &str,
        values: &mut Values,
        deadline: Instant,
    ) -> Result<()> {
        *self
            .deadline
            .lock()
            .map_err(|_| anyhow!("The regex deadline is unavailable."))? = deadline;
        self.context.with(|ctx| -> Result<()> {
            check_time(deadline)?;
            let extract: Function = ctx.globals().get("extract")?;
            let result: Object =
                match extract.call((pattern, group, subject, values.max_count, MAX_VALUE_BYTES)) {
                    Ok(result) => result,
                    Err(_) => {
                        ctx.catch();
                        check_time(deadline)?;
                        bail!("The regular expression exceeded its time or memory limit.");
                    }
                };
            for value in result.get::<_, Vec<String>>("values")? {
                values.store(value);
                if values.finished() {
                    break;
                }
            }
            values.truncated |= result.get::<_, bool>("truncated")?;
            Ok(())
        })
    }
}

#[derive(Debug)]
pub(super) struct Extractor {
    rules: Vec<ExtractionRule>,
    remaining: usize,
    regex: Option<RegexEngine>,
}

impl Clone for Extractor {
    fn clone(&self) -> Self {
        Self {
            rules: self.rules.clone(),
            remaining: self.remaining,
            regex: None,
        }
    }
}

impl std::fmt::Debug for RegexEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RegexEngine")
    }
}

impl Extractor {
    pub(super) fn new(rules: Vec<ExtractionRule>) -> Self {
        Self {
            rules,
            remaining: MAX_AUDIT_BYTES,
            regex: None,
        }
    }

    pub(super) fn empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub(super) fn unavailable(&self) -> Option<Value> {
        (!self.empty()).then(|| {
            Value::Array(
                self.rules
                    .iter()
                    .map(|rule| rule.observation(Status::Unavailable, None, &Values::default()))
                    .collect(),
            )
        })
    }

    pub(super) fn copy_observations(&mut self, observations: &Value) -> Value {
        let mut observations = observations.clone();
        for observation in observations.as_array_mut().into_iter().flatten() {
            if observation["status"] != "matched" {
                continue;
            }
            let mut retained = Values::new(MAX_MATCHES, self.remaining);
            for value in observation["values"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                retained.store(value.to_owned());
                if retained.finished() {
                    break;
                }
            }
            self.remaining = self.remaining.saturating_sub(retained.used);
            if retained.items.is_empty() {
                observation["status"] = json!("failed");
                observation["message"] =
                    json!("The audit reached its 16 MiB extraction value limit.");
                observation
                    .as_object_mut()
                    .map(|fields| fields.remove("truncated"));
            } else if retained.truncated {
                observation["truncated"] = json!(true);
            }
            observation["values"] = json!(retained.items);
        }
        observations
    }

    pub(super) fn run_page(&mut self, context: &Context) -> Vec<Value> {
        if self.rules.is_empty() {
            return Vec::new();
        }
        let deadline = Instant::now() + PAGE_TIME;
        let mut original = (!context.html.is_empty())
            .then(|| PageInput::new(&context.html, Ok(Some(&context.document))));
        let rendered = usable_rendered(context);
        let needs_dom = self.rules.iter().any(|rule| {
            rule.source == Source::Rendered
                && !matches!(
                    rule.expression,
                    Expression::Regex { .. } | Expression::Javascript(_)
                )
        });
        let rendered_document = parse_document(
            rendered,
            needs_dom,
            deadline.min(Instant::now() + RULE_TIME),
        );
        let mut rendered = rendered.map(|html| {
            PageInput::new(
                html,
                rendered_document
                    .as_ref()
                    .map(Option::as_ref)
                    .map_err(|message| *message),
            )
        });
        self.rules
            .iter()
            .map(|rule| {
                let input = match rule.source {
                    Source::Original => original.as_mut(),
                    Source::Rendered => rendered.as_mut(),
                };
                rule.execute(input, &mut self.regex, &mut self.remaining, deadline)
            })
            .collect()
    }
}

fn preview_rule(rule: &Value) -> Result<ExtractionRule, Value> {
    ExtractionRule::compile(rule).map_err(|error| {
        let name = rule["name"]
            .as_str()
            .map(str::trim)
            .filter(|name| valid_name(name))
            .unwrap_or_default();
        let source = if rule["source"] == "rendered" {
            Source::Rendered
        } else {
            Source::Original
        };
        let status = match error.downcast_ref::<XPathError>() {
            Some(XPathError::Interrupted) => "failed",
            _ => "invalid",
        };
        json!({"name":name, "source":source, "status":status, "values":[], "message":error.to_string()})
    })
}

fn usable_rendered(context: &Context) -> Option<&str> {
    context
        .rendered_html
        .as_deref()
        .filter(|html| !html.is_empty())
        .filter(|_| {
            context
                .render_diagnostics
                .as_ref()
                .and_then(|diagnostics| diagnostics["documentStatus"].as_u64())
                .is_none_or(|status| (200..300).contains(&status))
        })
}

/// A text-only projection. Never return executable markup or remote asset URLs.
pub(crate) fn picker_preview(html: &str) -> Value {
    let end = Instant::now() + PAGE_TIME;
    let Ok(Some(document)) = parse_document(Some(html), true, end) else {
        return json!({"message":"No usable HTML within preview limits."});
    };
    let visible = Selector::parse("body *").unwrap();
    let hidden=Selector::parse("script,style,noscript,template,textarea,select,iframe,object,[hidden],[aria-hidden=true i]").unwrap();
    let mut items = Vec::new();
    let mut limited = false;
    for element in document.select(&visible) {
        if items.len() >= 300 || Instant::now() >= end {
            limited = true;
            break;
        }
        let mut ancestors =
            std::iter::once(element).chain(element.ancestors().filter_map(ElementRef::wrap));
        if ancestors
            .by_ref()
            .take(MAX_DOM_DEPTH)
            .any(|el| hidden.matches(&el))
        {
            continue;
        }
        if ancestors.next().is_some() {
            limited = true;
            continue;
        }
        // Keep the semantic container selectable when a price or a link
        // wraps its text in inline elements. Never include hidden descendants.
        let mut label = String::new();
        for node in element.descendants().take(128) {
            let Some(text) = node.value().as_text() else {
                continue;
            };
            if node
                .ancestors()
                .take_while(|n| n.id() != element.id())
                .filter_map(ElementRef::wrap)
                .any(|el| hidden.matches(&el))
            {
                continue;
            }
            label.extend(text.chars().take(140));
            if label.chars().count() >= 140 {
                break;
            }
        }
        if label.trim().is_empty() {
            label = element
                .attr("alt")
                .unwrap_or_default()
                .chars()
                .take(140)
                .collect();
        }
        if label.trim().is_empty() {
            continue;
        }
        let label = label.trim().chars().take(140).collect::<String>();
        let tag = element.value().name();
        let safe = |s: &str| {
            s.len() <= 64
                && s.starts_with(|c: char| c.is_ascii_alphabetic())
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        };
        if !safe(tag) {
            continue;
        }
        let (css, xpath) = if let Some(id) = element.attr("id").filter(|id| safe(id)) {
            (format!("#{id}"), format!("//*[@id='{id}']"))
        } else if let Some(class) = element.value().classes().find(|class| safe(class)) {
            (
                format!("{tag}.{class}"),
                format!("//{tag}[contains(concat(' ',normalize-space(@class),' '),' {class} ')]"),
            )
        } else {
            let position = element
                .prev_siblings()
                .filter_map(ElementRef::wrap)
                .filter(|el| el.value().name() == tag)
                .count()
                + 1;
            let parent = element
                .parent()
                .and_then(ElementRef::wrap)
                .map(|p| p.value().name())
                .filter(|s| safe(s))
                .unwrap_or("*");
            (
                format!("{parent} > {tag}:nth-of-type({position})"),
                format!("//{parent}/{tag}[{position}]"),
            )
        };
        items.push(json!({"label":label.trim(),"tag":tag,"css":css,"xpath":xpath}));
    }
    json!({"items":items,"limited":limited})
}

#[test]
fn picker_rules_round_trip_without_script_content() {
    let html = "<main><script>hidden</script><h1 id='title'>Book</h1><p class='price'>$5</p><p class='price'>$4</p></main>";
    let outline = picker_preview(html);
    let items = outline["items"].as_array().unwrap();
    assert!(!outline.to_string().contains("hidden"));
    let price = items.iter().find(|item| item["label"] == "$5").unwrap();
    let nested =
        picker_preview("<a class='product'><span hidden>secret</span><strong>Book</strong></a>");
    assert_eq!(nested["items"][0]["css"], "a.product");
    assert_eq!(nested["items"][0]["label"], "Book");
    for method in ["css", "xpath"] {
        let rule =
            json!({"name":"Price","method":method,"expression":price[method],"multiple":true});
        assert_eq!(
            preview_extraction(&rule, html)["values"],
            json!(["$5", "$4"])
        );
    }
}

pub(crate) fn preview_url(
    rule: &Value,
    url: &url::Url,
    cancel: Arc<AtomicBool>,
    network: Option<&str>,
    picker: Option<&mut String>,
) -> Value {
    use crate::{browser, context::Fetcher, crawler};
    let rule = match preview_rule(rule) {
        Ok(rule) => rule,
        Err(result) => return result,
    };
    // A one-seed list uses normal robots, pacing and redirect policy without
    // enqueuing links, discovering sitemaps or running any scoring checks.
    let options = crawler::CrawlOptions {
        max_pages: 1,
        concurrency: 1,
        seed_urls: vec![url.to_string()],
        timeout_ms: 10_000,
        deadline: Some(Instant::now() + Duration::from_secs(20)),
        filter: crate::url_filter::UrlFilterOptions {
            drop_query_prefixes: vec![],
            ..Default::default()
        },
        ..Default::default()
    };
    let Ok(mut fetcher) = Fetcher::new(url, options.timeout_ms)
        .with_cancel(cancel.clone())
        .restrict_origins(vec![url.origin()])
        .with_network_profile(network, false)
    else {
        return rule.observation(
            Status::Failed,
            Some("Local network profile unavailable for this site."),
            &Values::default(),
        );
    };
    fetcher.crawl_deadline = options.deadline;
    let render = |url: &str, fetcher: &Fetcher| {
        browser::render(
            url,
            fetcher,
            &browser::BrowserOptions {
                timeout_ms: options.timeout_ms,
                ..Default::default()
            },
            cancel.clone(),
        )
    };
    let renderer = (rule.source == Source::Rendered).then_some(&render as &crawler::PageRenderer);
    let result = crawler::crawl_with_renderer(
        url.as_str(),
        &options,
        fetcher,
        cancel.clone(),
        renderer,
        |_| {},
    );
    let Ok(crawl) = result else {
        return rule.observation(
            Status::Failed,
            Some("Unable to collect the preview within network policy and resource limits."),
            &Values::default(),
        );
    };
    let Some(page) = crawl
        .pages
        .first()
        .filter(|page| (200..300).contains(&page.status))
    else {
        return rule.observation(
            Status::Unavailable,
            Some("No usable HTML was collected. Check robots.txt, redirects and the response status."),
            &Values::default(),
        );
    };
    if let Some(snapshot) = picker {
        let html = if rule.source == Source::Rendered {
            usable_rendered(page).unwrap_or_default()
        } else {
            &page.html
        };
        let outline = picker_preview(html);
        if outline["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            snapshot.push_str(html);
        }
        return outline;
    }
    Extractor::new(vec![rule]).run_page(page).remove(0)
}

pub(crate) fn preview_extraction(rule: &Value, html: &str) -> Value {
    let rule = match preview_rule(rule) {
        Ok(rule) => rule,
        Err(result) => return result,
    };
    let deadline = Instant::now() + RULE_TIME;
    let html = Some(html).filter(|html| !html.is_empty());
    let document = parse_document(
        html,
        !matches!(rule.expression, Expression::Regex { .. }),
        deadline,
    );
    let mut input = html.map(|html| {
        PageInput::new(
            html,
            document
                .as_ref()
                .map(Option::as_ref)
                .map_err(|message| *message),
        )
    });
    let mut remaining = MAX_RESULT_BYTES;
    rule.execute(input.as_mut(), &mut None, &mut remaining, deadline)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML: &str = "<!doctype html><main><p class='name'>Violet <b>teapot</b></p><p class='name'>Blue cup</p><button disabled>Reserve</button><i data-price='12.50'></i><i data-price='9.00'></i></main>";

    fn spec(method: &str, expression: &str) -> Value {
        json!({"name":method,"method":method,"expression":expression,"multiple":true})
    }

    #[test]
    fn javascript_has_only_its_source_and_a_fresh_bounded_realm() {
        let mut rule = spec(
            "javascript",
            r#"globalThis.token=1;return [html.trim().toUpperCase(), "two", "three"]"#,
        );
        rule["multiple"] = json!(true);
        rule["max_matches"] = json!(2);
        let result = preview_extraction(&rule, " abc ");
        assert_eq!(result["values"], json!(["ABC", "two"]));
        assert_eq!(result["truncated"], true);
        for body in [
            "return [token]",
            "return fetch('bad')",
            "return document.cookie",
            "return process.env",
            "return require('fs')",
            "while(true){}",
            "throw html",
            "return [1]",
        ] {
            let result = preview_extraction(&spec("javascript", body), "private");
            assert_eq!(result["status"], "failed", "{body}");
            assert!(!result.to_string().contains("private"));
        }
        assert_eq!(
            preview_extraction(&spec("javascript", "return ("), "abc")["status"],
            "invalid"
        );
        assert_eq!(
            preview_extraction(&spec("javascript", "return null"), "abc")["status"],
            "missing"
        );
    }

    #[test]
    fn structured_paths_preserve_raw_strings_order_and_types() {
        let html = r#"<script type="application/json; charset=utf-8">{"a/b":{"x~y":["A  B","A  B",null,0,true]}}</script>
            <script type="application/ld+json">{"@graph":[{"name":"a\n b"},{"name":"&amp;"}]}</script>
            <script type="APPLICATION/LD+JSON">{"@graph":[{"name":"<b>raw</b>"}]}</script>
            <script>throw new Error('never execute');</script>"#;
        let mut rule = spec("json", "/a~1b/x~0y/*");
        assert_eq!(
            preview_extraction(&rule, html)["values"],
            json!(["A  B", "A  B", "null", "0", "true"])
        );
        rule["output"] = json!("json");
        assert_eq!(preview_extraction(&rule, html)["values"][0], r#""A  B""#);
        let linked = spec("json-ld", "/@graph/*/name");
        assert_eq!(
            preview_extraction(&linked, html)["values"],
            json!(["a\n b", "&amp;", "<b>raw</b>"])
        );
        assert_eq!(
            preview_extraction(&spec("json", "/missing"), html)["status"],
            "missing"
        );
        for bad in ["$.name", "/a~b", "/x~"] {
            assert_eq!(
                preview_extraction(&spec("json", bad), html)["status"],
                "invalid"
            );
        }
        let mut page = Context::from_html("https://example.test/", html);
        page.rendered_html = Some(
            r#"<script type="application/ld+json">{"@graph":[{"name":"Rendered"}]}</script>"#
                .into(),
        );
        let mut rendered = linked.clone();
        rendered["source"] = json!("rendered");
        assert_eq!(
            Extractor::new(vec![ExtractionRule::compile(&rendered).unwrap()]).run_page(&page)[0]["values"],
            json!(["Rendered"])
        );
    }

    #[test]
    fn malformed_or_oversized_data_cannot_disable_other_rules() {
        for data in [
            "{bad}".to_owned(),
            " ".repeat(256 * 1024 + 1),
            "[".repeat(200),
        ] {
            let input = format!(r#"<script type="application/json">{data}</script><p>Other</p>"#);
            let mut runner = super::super::CustomRunner::new(
                &json!({"extract":[spec("json","/a"),spec("css","p")]}),
            )
            .unwrap();
            let rows = runner.observe_page(&Context::from_html("https://example.test/", &input));
            assert_eq!(rows[0]["status"], "failed");
            assert_eq!(rows[1]["values"], json!(["Other"]));
        }
    }

    #[test]
    fn short_and_full_forms_share_validation_and_explicit_value_limits() {
        let input = "<a>absent</a><a href='  a  b '>link</a><a href=''>empty</a>";
        let attr = json!({"name":"Links","selector":"a","attribute":"HREF","multiple":true});
        assert_eq!(
            preview_extraction(&attr, input)["values"],
            json!(["  a  b ", ""])
        );
        assert!(
            super::super::CustomRunner::new(
                &json!({"extract":[attr,{"name":"links","method":"css","expression":"a"}]})
            )
            .is_err()
        );
        for method in ["css", "regex", "xpath"] {
            let mut rule = spec(
                method,
                match method {
                    "css" => "p",
                    "regex" => "word",
                    _ => "//p",
                },
            );
            let input = "<p>word</p>".repeat(101);
            for limit in [0, 1, 101] {
                rule["max_matches"] = json!(limit);
                assert_eq!(preview_extraction(&rule, &input)["status"], "invalid");
            }
            rule["max_matches"] = json!(100);
            let output = preview_extraction(&rule, &input);
            assert_eq!(output["values"].as_array().unwrap().len(), 100);
            assert_eq!(output["truncated"], true);
            assert!(output["message"].as_str().unwrap().contains("100"));
        }
    }

    #[test]
    fn cancelled_url_preview_stops_before_transport() {
        let result = preview_url(
            &spec("css", "p"),
            &url::Url::parse("https://example.invalid/").unwrap(),
            Arc::new(AtomicBool::new(true)),
            None,
            None,
        );
        assert_eq!(result["status"], "failed");
        assert_eq!(result["values"], json!([]));
    }

    #[test]
    fn original_css_xpath_and_regex_cover_native_output_modes() {
        let css = spec("css", ".name");
        assert_eq!(
            preview_extraction(&css, HTML)["values"],
            json!(["Violet teapot", "Blue cup"])
        );
        let mut html = spec("css", ".name:first-child");
        html["output"] = json!("html");
        let preview = preview_extraction(&html, HTML);
        assert_eq!(preview["status"], "matched");
        assert!(
            preview["values"][0]
                .as_str()
                .unwrap()
                .ends_with("Violet <b>teapot</b></p>")
        );
        let mut attribute = spec("css", "button");
        attribute["output"] = json!("attribute");
        attribute["attribute"] = json!("disabled");
        assert_eq!(preview_extraction(&attribute, HTML)["values"], json!([""]));
        attribute["attribute"] = json!("missing");
        assert_eq!(preview_extraction(&attribute, HTML)["status"], "missing");
        assert_eq!(
            preview_extraction(&spec("xpath", "//i/@data-price"), HTML)["values"],
            json!(["12.50", "9.00"])
        );
        assert_eq!(
            preview_extraction(&spec("xpath", "count(//p)"), HTML)["values"],
            json!(["2"])
        );
        assert_eq!(
            preview_extraction(&spec("xpath", "//button/@disabled"), HTML)["values"],
            json!([""])
        );
        let mut regex = spec("regex", r"(?<=data-price=')([0-9.]+)");
        regex["group"] = json!(1);
        assert_eq!(
            preview_extraction(&regex, HTML)["values"],
            json!(["12.50", "9.00"])
        );
        regex["expression"] = json!("(b?)a");
        assert_eq!(
            preview_extraction(&regex, "a ba")["values"],
            json!(["", "b"])
        );
        regex["expression"] = json!("(b)?a");
        assert_eq!(preview_extraction(&regex, "a ba")["values"], json!(["b"]));
    }

    #[test]
    fn extraction_distinguishes_invalid_failed_and_unavailable() {
        for (method, malformed) in [("css", "p["), ("xpath", "//p trailing"), ("regex", ")(")] {
            assert_eq!(
                preview_extraction(&spec(method, malformed), HTML)["status"],
                "invalid"
            );
        }
        let mut group = spec("regex", "(x)");
        group["group"] = json!(2);
        assert_eq!(preview_extraction(&group, "x")["status"], "invalid");
        let mut name = spec("css", ".name");
        name["name"] = json!("ق".repeat(100));
        assert_eq!(preview_extraction(&name, HTML)["status"], "matched");
        name["name"] = json!("x".repeat(20_000));
        name["source"] = json!("x".repeat(20_000));
        let invalid = preview_extraction(&name, HTML);
        assert_eq!(invalid["status"], "invalid");
        assert_eq!(invalid["name"], "");
        assert_eq!(invalid["source"], "original");
        assert_eq!(
            preview_extraction(&spec("css", "p"), "")["status"],
            "unavailable"
        );
        let oversized = "a".repeat(MAX_EXTRACTION_INPUT_BYTES + 1);
        assert_eq!(
            preview_extraction(&spec("regex", "a"), &oversized)["status"],
            "failed"
        );
        let dense = "<br>".repeat(MAX_DOM_NODES + 1);
        assert_eq!(
            preview_extraction(&spec("css", "br"), &dense)["status"],
            "failed"
        );
        // Existing ECMAScript execution machinery interrupts bounded patterns
        // that are too expensive on this sample and leaves later rules usable.
        let expensive =
            preview_extraction(&spec("regex", "^(a+)+$"), &format!("{}!", "a".repeat(40)));
        assert_eq!(expensive["status"], "failed");
        assert_eq!(
            preview_extraction(&spec("regex", "a+"), "aa")["values"],
            json!(["aa"])
        );
    }

    #[test]
    fn rendered_rules_require_the_actual_collected_source() {
        let mut rule = spec("xpath", "//p");
        rule["source"] = json!("rendered");
        let mut extractor = Extractor::new(vec![ExtractionRule::compile(&rule).unwrap()]);
        let mut page = Context::from_html("https://example.test/", "<p>Original</p>");
        assert_eq!(extractor.run_page(&page)[0]["status"], "unavailable");
        page.rendered_html = Some("<p>Rendered</p>".to_owned());
        assert_eq!(extractor.run_page(&page)[0]["values"], json!(["Rendered"]));
        page.render_diagnostics = Some(json!({"documentStatus":503}));
        assert_eq!(extractor.run_page(&page)[0]["status"], "unavailable");
    }

    #[test]
    fn value_limits_keep_unicode_and_charge_duplicate_and_empty_results() {
        let html = "<b>ی</b>".repeat(37);
        let preview = preview_extraction(&spec("css", "b"), &html);
        assert_eq!(preview["values"].as_array().unwrap().len(), DEFAULT_MATCHES);
        assert_eq!(preview["truncated"], true);
        let long = format!("<p>{}</p>", "🫖".repeat(1_000));
        let preview = preview_extraction(&spec("css", "p"), &long);
        assert_eq!(
            preview["values"][0].as_str().unwrap().len(),
            MAX_VALUE_BYTES
        );
        assert_eq!(preview["truncated"], true);
        let mut extractor =
            Extractor::new(vec![ExtractionRule::compile(&spec("css", "p")).unwrap()]);
        extractor.remaining = MIN_VALUE_CHARGE * 2;
        let page = Context::from_html("https://example.test/", "<p></p><p></p><p></p>");
        let observed = extractor.run_page(&page);
        assert_eq!(observed[0]["values"], json!(["", ""]));
        assert_eq!(observed[0]["truncated"], true);
        assert_eq!(
            extractor.copy_observations(&json!(observed))[0]["status"],
            "failed"
        );
        assert_eq!(extractor.run_page(&page)[0]["status"], "failed");
    }

    #[test]
    fn common_selectors_remain_available_and_deep_backtracking_is_bounded() {
        let rule = spec("css", "main > div p.name");
        let html = "<main><div><p class=name>One</p></div></main>";
        assert_eq!(preview_extraction(&rule, html)["values"], json!(["One"]));
        assert_eq!(
            preview_extraction(
                &spec("css", r"#status\:first"),
                "<p id='status:first'>Literal</p>"
            )["values"],
            json!(["Literal"])
        );
        let deep = format!("{}<p>One</p>{}", "<div>".repeat(60), "</div>".repeat(60));
        let rule = spec("css", ".root div div div div p");
        assert_eq!(preview_extraction(&rule, &deep)["status"], "failed");
    }

    #[test]
    fn css_uses_parsed_document_order_and_xpath_attribute_output_uses_element_attributes() {
        let html = "<table><tr><td class=sample>Cell</td></tr><div class=sample>Note</div></table>";
        assert_eq!(
            preview_extraction(&spec("css", ".sample"), html)["values"],
            json!(["Note", "Cell"])
        );
        assert_eq!(
            preview_extraction(&spec("css", ".sample:first"), html)["values"],
            json!(["Note"])
        );
        let mut rule = spec("xpath", "//time/@datetime");
        rule["output"] = json!("attribute");
        rule["attribute"] = json!("class");
        let html = "<time datetime=2026-12-01 class=meeting>December</time>";
        assert_eq!(preview_extraction(&rule, html)["status"], "missing");
        rule["expression"] = json!("//time");
        assert_eq!(
            preview_extraction(&rule, html)["values"],
            json!(["meeting"])
        );
    }

    #[test]
    fn selector_and_expression_share_limits_and_profile_order() {
        let mut custom = super::super::CustomRunner::new(
            &json!({"extract":[{"name":"First","selector":"b","multiple":true},
                {"name":"All","method":"css","expression":"b","multiple":true,"max_matches":25}]}),
        )
        .unwrap();
        let page = Context::from_html("https://example.test/", &"<b>value</b>".repeat(25));
        let result = custom.observe_page(&page);
        custom.run_page(&page);
        assert_eq!(
            result[0]["values"].as_array().unwrap().len(),
            DEFAULT_MATCHES
        );
        assert_eq!(result[0]["truncated"], true);
        assert_eq!(result[1]["values"].as_array().unwrap().len(), 25);
        assert!(result[1].get("truncated").is_none());
        let results = custom.results();
        assert_eq!(result.len(), 2);
        for (i, observation) in result.iter().enumerate() {
            let item = &results["extractions"][i]["pages"][0];
            assert_eq!(item["values"], observation["values"]);
            assert_eq!(item["truncated"], observation["truncated"]);
        }
    }

    #[test]
    fn prepared_extraction_rules_cover_ten_thousand_pages() {
        let rules = [
            spec("css", "main p.name"),
            spec("xpath", "//i/@data-price"),
            spec("regex", r"[0-9]+\.[0-9]+"),
        ];
        let mut extractor = Extractor::new(
            rules
                .iter()
                .map(|rule| ExtractionRule::compile(rule).unwrap())
                .collect(),
        );
        let page = Context::from_html("https://example.test/", HTML);
        // A page can lose its entire budget while waiting for CPU. No
        // rule may treat that as a missing value or consume output quota.
        let mut input = PageInput::new(&page.html, Ok(Some(&page.document)));
        let expired = Instant::now();
        for rule in &extractor.rules {
            let result = rule.execute(
                Some(&mut input),
                &mut extractor.regex,
                &mut extractor.remaining,
                expired,
            );
            assert_eq!(result["status"], "failed");
            assert_eq!(result["values"], json!([]));
            assert_eq!(result["message"], "Extraction exceeded the time limit.");
        }
        assert_eq!(extractor.remaining, MAX_AUDIT_BYTES);
        let started = Instant::now();
        for index in 0..10_000 {
            let observations = extractor.run_page(&page);
            for observation in &observations {
                assert_eq!(
                    observation["status"], "matched",
                    "page {index}: {observation}"
                );
            }
            assert_eq!(observations[0]["values"][0], "Violet teapot");
            assert_eq!(observations[1]["values"], json!(["12.50", "9.00"]));
            assert_eq!(observations[2]["values"], json!(["12.50", "9.00"]));
        }
        eprintln!(
            "10,000 collected HTML pages with three prepared rules: {:?}",
            started.elapsed()
        );
    }
}
