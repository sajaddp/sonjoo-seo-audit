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
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(crate) const MAX_EXTRACTION_INPUT_BYTES: usize = 2 * 1024 * 1024;
pub(crate) const MAX_EXTRACTION_RULES: usize = 16;
const MAX_NAME_CHARS: usize = 100;
const MAX_EXPRESSION_BYTES: usize = 1024;
const MAX_DOM_NODES: usize = 25_000;
const MAX_DOM_DEPTH: usize = 128;
const MAX_CSS_WALKS_PER_NODE: usize = 500_000;
const MAX_MATCHES: usize = 20;
const MAX_VALUE_BYTES: usize = 2048;
const MAX_RESULT_BYTES: usize = 4096;
const MAX_AUDIT_BYTES: usize = 16 * 1024 * 1024;
const MIN_VALUE_CHARGE: usize = 8;
const RULE_TIME: Duration = Duration::from_millis(50);
const PAGE_TIME: Duration = Duration::from_millis(150);

pub(super) fn is_extended(value: &Value) -> bool {
    ["method", "source", "output", "expression", "group"]
        .iter()
        .any(|field| value.get(field).is_some())
}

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
}

#[derive(Clone, Debug)]
enum Expression {
    Css(CompiledSelector, CssWork),
    XPath(String),
    Regex { pattern: String, group: usize },
}

#[derive(Clone, Debug)]
pub(super) struct ExtractionRule {
    name: String,
    source: Source,
    output: Output,
    multiple: bool,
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
                Output::Attribute(attribute.to_owned())
            }
            _ => bail!("Output must be text, attribute, or html."),
        };
        let multiple = match fields.get("multiple") {
            Some(value) => value
                .as_bool()
                .ok_or_else(|| anyhow!("Multiple must be true or false."))?,
            None => false,
        };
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
                    bail!("Invalid CSS selector: {message}");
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
                let selector = match Selector::parse(expression) {
                    Ok(base) => CompiledSelector {
                        base,
                        pseudos: Vec::new(),
                    },
                    Err(_) => compile_selector(expression)
                        .map_err(|error| anyhow!("Invalid CSS selector: {error}"))?,
                };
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
            _ => bail!("Method must be css, xpath, or regex."),
        };
        Ok(Self {
            name: name.to_owned(),
            source,
            output,
            multiple,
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
        let mut values = Values::new(self.multiple, *remaining);
        let Some(input) = input else {
            return self.observation(Status::Unavailable, None, &values);
        };
        if input.html.len() > MAX_EXTRACTION_INPUT_BYTES {
            return self.observation(
                Status::Failed,
                Some("The HTML exceeds the extraction input limit."),
                &values,
            );
        }
        if *remaining < MIN_VALUE_CHARGE {
            return self.observation(
                Status::Failed,
                Some("The audit reached its extraction storage limit."),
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
        self.observation(status, None, &values)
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

    fn store_element(&self, element: ElementRef<'_>, values: &mut Values) {
        let output = match &self.output {
            Output::Text => Some(clean_value(&element.text().collect::<String>())),
            Output::Attribute(name) => element.value().attr(name).map(str::to_owned),
            Output::Html => Some(element.html()),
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
pub(super) struct Values {
    items: Vec<String>,
    used: usize,
    max_count: usize,
    max_bytes: usize,
    truncated: bool,
    stopped: bool,
}

impl Values {
    fn new(multiple: bool, remaining: usize) -> Self {
        Self {
            max_count: if multiple { MAX_MATCHES } else { 1 },
            max_bytes: remaining.min(MAX_RESULT_BYTES),
            ..Self::default()
        }
    }

    pub(super) fn store(&mut self, mut value: String) {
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

    pub(super) fn finished(&self) -> bool {
        self.stopped || self.max_count == 1 && !self.items.is_empty()
    }
}

struct PageInput<'a> {
    html: &'a str,
    document: std::result::Result<Option<&'a Html>, &'static str>,
    dom_bounds: Option<DomBounds>,
    xpath: Option<XPathDom<'a>>,
}

impl<'a> PageInput<'a> {
    fn new(html: &'a str, document: std::result::Result<Option<&'a Html>, &'static str>) -> Self {
        Self {
            html,
            document,
            dom_bounds: None,
            xpath: None,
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
                    "The HTML document exceeds the extraction node limit."
                );
                if index.is_multiple_of(64) {
                    check_time(deadline)?;
                }
                let depth = node.ancestors().take(MAX_DOM_DEPTH + 1).count();
                ensure!(
                    depth <= MAX_DOM_DEPTH,
                    "The HTML document exceeds the extraction depth limit."
                );
                bounds.nodes = index + 1;
                bounds.depth = bounds.depth.max(depth);
                bounds.siblings = bounds.siblings.max(node.children().count());
            }
            self.dom_bounds = Some(bounds);
        }
        Ok(document)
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
                            "The HTML document exceeds the extraction node limit."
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
                "The HTML document exceeds the extraction node limit."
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
    legacy_names: HashMap<usize, String>,
    remaining: usize,
    regex: Option<RegexEngine>,
}

impl Clone for Extractor {
    fn clone(&self) -> Self {
        Self {
            rules: self.rules.clone(),
            legacy_names: self.legacy_names.clone(),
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
    pub(super) fn new(input: &[Value], legacy: &[Value]) -> Result<Self> {
        let rules = input
            .iter()
            .map(ExtractionRule::compile)
            .collect::<Result<Vec<_>>>()?;
        let mut names: HashSet<_> = rules.iter().map(|rule| rule.name.to_lowercase()).collect();
        let legacy_names = legacy
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let name = entry["name"].as_str().filter(|name| valid_name(name))?;
                names
                    .insert(name.trim().to_lowercase())
                    .then(|| (index, name.to_owned()))
            })
            .take(MAX_EXTRACTION_RULES.saturating_sub(rules.len()))
            .collect();
        Ok(Self {
            rules,
            legacy_names,
            remaining: MAX_AUDIT_BYTES,
            regex: None,
        })
    }

    pub(super) fn empty(&self) -> bool {
        self.rules.is_empty() && self.legacy_names.is_empty()
    }

    pub(super) fn unavailable(&self) -> Option<Value> {
        if self.empty() {
            return None;
        }
        let mut values: Vec<_> = self
            .rules
            .iter()
            .map(|rule| rule.observation(Status::Unavailable, None, &Values::default()))
            .collect();
        let mut legacy: Vec<_> = self.legacy_names.iter().collect();
        legacy.sort_unstable_by_key(|(index, _)| **index);
        values.extend(legacy.into_iter().map(|(_, name)| {
            json!(Observation {
                name,
                source: Source::Original,
                status: Status::Unavailable,
                values: &[],
                message: None,
                truncated: false,
            })
        }));
        Some(Value::Array(values))
    }

    pub(super) fn legacy_values(&self, index: usize, multiple: bool) -> Option<Values> {
        self.legacy_names
            .contains_key(&index)
            .then(|| Values::new(multiple, self.remaining))
    }

    pub(super) fn legacy_observation(
        &mut self,
        index: usize,
        mut values: Values,
        html_available: bool,
        error: bool,
    ) -> Option<Value> {
        let name = self.legacy_names.get(&index)?;
        let (status, message) = if !html_available {
            (Status::Unavailable, None)
        } else if error {
            (
                Status::Failed,
                Some("The CSS selector could not be evaluated."),
            )
        } else if self.remaining < MIN_VALUE_CHARGE {
            (
                Status::Failed,
                Some("The audit reached its extraction storage limit."),
            )
        } else if values.items.is_empty() {
            (Status::Missing, None)
        } else {
            (Status::Matched, None)
        };
        if !matches!(status, Status::Matched) {
            values = Values::default();
        }
        self.remaining = self.remaining.saturating_sub(values.used);
        Some(json!(Observation {
            name,
            source: Source::Original,
            status,
            message,
            values: &values.items,
            truncated: values.truncated
        }))
    }

    pub(super) fn copy_observations(&mut self, observations: &Value) -> Value {
        let mut observations = observations.clone();
        for observation in observations.as_array_mut().into_iter().flatten() {
            if observation["status"] != "matched" {
                continue;
            }
            let mut retained = Values::new(true, self.remaining);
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
                observation["message"] = json!("The audit reached its extraction storage limit.");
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
        let rendered = context
            .rendered_html
            .as_deref()
            .filter(|html| !html.is_empty())
            .filter(|_| {
                context
                    .render_diagnostics
                    .as_ref()
                    .and_then(|diagnostics| diagnostics["documentStatus"].as_u64())
                    .is_none_or(|status| (200..300).contains(&status))
            });
        let needs_dom = self.rules.iter().any(|rule| {
            rule.source == Source::Rendered && !matches!(rule.expression, Expression::Regex { .. })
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

pub(crate) fn preview_extraction(rule: &Value, html: &str) -> Value {
    let rule = match ExtractionRule::compile(rule) {
        Ok(rule) => rule,
        Err(error) => {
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
            return json!({"name":name, "source":source, "status":status, "values":[], "message":error.to_string()});
        }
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
        let mut extractor = Extractor::new(&[rule], &[]).unwrap();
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
        assert_eq!(preview["values"].as_array().unwrap().len(), MAX_MATCHES);
        assert_eq!(preview["truncated"], true);
        let long = format!("<p>{}</p>", "🫖".repeat(1_000));
        let preview = preview_extraction(&spec("css", "p"), &long);
        assert_eq!(
            preview["values"][0].as_str().unwrap().len(),
            MAX_VALUE_BYTES
        );
        assert_eq!(preview["truncated"], true);
        let mut extractor = Extractor::new(&[spec("css", "p")], &[]).unwrap();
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
    fn legacy_inventory_projection_keeps_the_existing_full_report_values() {
        let mut custom = super::super::CustomRunner::new(
            &json!({"extract":[{"name":"Legacy","selector":"b","multiple":true}]}),
        )
        .unwrap();
        let page = Context::from_html("https://example.test/", &"<b>value</b>".repeat(25));
        let result = custom.run_page_with_extractions(&page).unwrap();
        assert_eq!(result[0]["values"].as_array().unwrap().len(), MAX_MATCHES);
        assert_eq!(result[0]["truncated"], true);
        assert_eq!(
            custom.results()["extractions"][0]["pages"][0]["values"]
                .as_array()
                .unwrap()
                .len(),
            25
        );
    }

    #[test]
    fn prepared_extraction_rules_cover_ten_thousand_pages() {
        let rules = [
            spec("css", "main p.name"),
            spec("xpath", "//i/@data-price"),
            spec("regex", r"[0-9]+\.[0-9]+"),
        ];
        let mut extractor = Extractor::new(&rules, &[]).unwrap();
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
