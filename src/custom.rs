//! Per-run custom checks. Native ECMAScript expressions have time and memory limits.
//! Port of SEOmator f43ba12 (MIT).
use crate::{
    config::{did_you_mean, ValidationIssue},
    context::Context,
};
use anyhow::{anyhow, bail, Result};
use rquickjs::{Context as JsContext, Runtime};
use scraper::{ElementRef, Selector};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    sync::LazyLock,
    time::{Duration, Instant},
};
pub const REGEX_TIME_LIMIT_MS: u64 = 50;
const LISTED_PAGES: usize = 50;
const SEARCH_KEYS: &[&str] = &[
    "name", "where", "selector", "text", "match", "expect", "severity", "fail_ci", "scope",
];
const EXTRACT_KEYS: &[&str] = &["name", "selector", "attribute", "multiple"];
fn js_runtime() -> Result<(Runtime, JsContext)> {
    let runtime = Runtime::new()
        .map_err(|error| anyhow!("Cannot initialize regular expression engine: {error}"))?;
    runtime.set_memory_limit(64 * 1024 * 1024);
    runtime.set_max_stack_size(1024 * 1024);
    let deadline = Instant::now() + Duration::from_millis(REGEX_TIME_LIMIT_MS);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = JsContext::full(&runtime)
        .map_err(|error| anyhow!("Cannot initialize regex context: {error}"))?;
    Ok((runtime, context))
}
pub fn regex_problem(pattern: &str) -> Option<String> {
    let Ok((_runtime, context)) = js_runtime() else {
        return Some("Regular expression engine could not start".into());
    };
    context.with(|context|{if context.globals().set("pattern",pattern).is_err(){return Some("Regular expression exceeds the memory limit".into())}context.eval::<Option<String>,_>("(() => { try { new RegExp(pattern); return null; } catch (e) { return e.message; } })()").unwrap_or_else(|_|Some("Regular expression compilation exceeded the time or memory limit".into())).map(|message|node_regex_diagnostic(pattern,&message))})
}
fn node_regex_diagnostic(pattern: &str, message: &str) -> String {
    let reason = match message {
        "expecting ')'" => "Unterminated group",
        "invalid group" => "Invalid group",
        "invalid group name" | "expecting group name" => "Invalid capture group name",
        "duplicate group name" => "Duplicate capture group name",
        "group name not defined" => "Invalid named capture referenced",
        "invalid class range" => "Range out of order in character class",
        "invalid repetition count" => "numbers out of order in {} quantifier",
        "nothing to repeat" => "Nothing to repeat",
        "extraneous characters at the end" => "Unmatched ')'",
        "unexpected end" if pattern.ends_with('\\') => "\\ at end of pattern",
        "unexpected end" | "expecting ']'" => "Unterminated character class",
        "syntax error" => "Lone quantifier brackets",
        _ => message,
    };
    format!("Invalid regular expression: /{pattern}/: {reason}")
}
pub fn regex_test(pattern: &str, subject: &str) -> Option<bool> {
    let (_runtime, context) = js_runtime().ok()?;
    context.with(|context| {
        context.globals().set("pattern", pattern).ok()?;
        context.globals().set("subject", subject).ok()?;
        context
            .eval::<bool, _>("new RegExp(pattern).test(subject)")
            .ok()
    })
}
pub fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.),
        Value::String(value) => !value.is_empty(),
        _ => true,
    }
}
pub fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(value) => value.to_string(),
        Value::String(value) => value.clone(),
        Value::Number(value) => {
            let number = value.as_f64().unwrap_or(0.);
            if number.fract() == 0. {
                format!("{number:.0}")
            } else {
                value.to_string()
            }
        }
        Value::Array(values) => values
            .iter()
            .map(|value| {
                if value.is_null() {
                    String::new()
                } else {
                    js_string(value)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}
fn defaulted<'a>(entry: &'a Value, key: &str, default: &'a str) -> Cow<'a, str> {
    if entry[key].is_null() {
        Cow::Borrowed(default)
    } else if let Some(value) = entry[key].as_str() {
        Cow::Borrowed(value)
    } else {
        Cow::Owned(js_string(&entry[key]))
    }
}
fn label(kind: &str, index: usize, name: &Value) -> String {
    let suffix = name
        .as_str()
        .filter(|name| !name.is_empty())
        .map(|name| format!(" (\"{name}\")"))
        .unwrap_or_default();
    format!("custom.{kind}[{index}]{suffix}")
}
fn problem(path: &str, message: impl Into<String>) -> ValidationIssue {
    ValidationIssue {
        path: path.into(),
        message: message.into(),
        value: None,
    }
}
fn selector_syntax_problem(selector: &str) -> Option<String> {
    let mut square = 0;
    let mut round = 0;
    let mut quote = None;
    let mut escaped = false;
    for character in selector.chars() {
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
                quote = None
            }
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '[' => square += 1,
            ']' => {
                if square == 0 {
                    return Some("Unmatched selector: ]".into());
                }
                square -= 1
            }
            '(' => round += 1,
            ')' => {
                if round == 0 {
                    return Some("Unmatched selector: )".into());
                }
                round -= 1
            }
            _ => {}
        }
    }
    if square > 0 {
        return Some(if selector.trim_end().ends_with('[') {
            "Expected name, found ".into()
        } else {
            "Attribute selector didn't terminate".into()
        });
    }
    if round > 0 {
        return Some("Parenthesis not matched".into());
    }
    if quote.is_some() {
        return Some("Attribute value didn't end".into());
    }
    None
}
fn selector_problem(selector: &str) -> Option<String> {
    selector_syntax_problem(selector).or_else(|| {
        compile_selector(selector)
            .err()
            .map(|error| error.to_string())
    })
}
pub fn custom_config_problems(custom: &Value) -> Vec<ValidationIssue> {
    let mut problems = vec![];
    for (kind, keys) in [("search", SEARCH_KEYS), ("extract", EXTRACT_KEYS)] {
        let Some(entries) = custom[kind].as_array() else {
            if !custom[kind].is_null() {
                problems.push(problem(&format!("custom.{kind}"), "must be an array"));
            }
            continue;
        };
        for (index, entry) in entries.iter().enumerate() {
            let path = label(kind, index, &entry["name"]);
            if let Some(entry) = entry.as_object() {
                for key in entry.keys() {
                    if !keys.contains(&key.as_str()) {
                        problems.push(problem(
                            &path,
                            format!(
                                "unknown key \"{key}\".{} Valid keys: {}",
                                did_you_mean(
                                    key,
                                    &keys.iter().map(|key| (*key).into()).collect::<Vec<_>>()
                                ),
                                keys.join(", ")
                            ),
                        ));
                    }
                }
            }
            if !entry["name"]
                .as_str()
                .is_some_and(|name| !name.trim().is_empty())
            {
                problems.push(problem(&path, "needs a name"));
            }
            if kind == "search" {
                for (key, default, valid, message) in [
                    (
                        "where",
                        "text",
                        &["text", "html", "head", "body", "selector"][..],
                        "where must be text, html, head, body or selector",
                    ),
                    (
                        "match",
                        "literal",
                        &["literal", "regex"][..],
                        "match must be literal or regex",
                    ),
                    (
                        "expect",
                        "present",
                        &["present", "absent"][..],
                        "expect must be present or absent",
                    ),
                    (
                        "severity",
                        "warn",
                        &["warn", "fail"][..],
                        "severity must be warn or fail",
                    ),
                ] {
                    let value = defaulted(entry, key, default);
                    if !valid.contains(&value.as_ref()) {
                        problems.push(problem(&path, format!("{message}, not \"{value}\"")));
                    }
                }
                if defaulted(entry, "where", "text") == "selector" {
                    if !entry["selector"]
                        .as_str()
                        .is_some_and(|selector| !selector.is_empty())
                    {
                        problems.push(problem(&path, "needs a selector when where = \"selector\""));
                    } else if let Some(message) =
                        selector_problem(entry["selector"].as_str().unwrap())
                    {
                        problems.push(problem(
                            &path,
                            format!(
                                "selector \"{}\" is not valid CSS: {message}",
                                entry["selector"].as_str().unwrap()
                            ),
                        ));
                    }
                } else if !js_truthy(&entry["text"]) {
                    problems.push(problem(&path, "needs text to search for"));
                }
                if defaulted(entry, "match", "literal") == "regex" {
                    for field in ["text", "scope"] {
                        if let Some(pattern) =
                            entry[field].as_str().filter(|pattern| !pattern.is_empty())
                        {
                            if let Some(message) = regex_problem(pattern) {
                                problems.push(problem(
                                    &path,
                                    format!("{field} is not a valid regular expression: {message}"),
                                ));
                            }
                        }
                    }
                }
            } else if !entry["selector"]
                .as_str()
                .is_some_and(|selector| !selector.is_empty())
            {
                problems.push(problem(&path, "needs a selector"));
            } else if let Some(message) = selector_problem(entry["selector"].as_str().unwrap()) {
                problems.push(problem(
                    &path,
                    format!(
                        "selector \"{}\" is not valid CSS: {message}",
                        entry["selector"].as_str().unwrap()
                    ),
                ));
            }
        }
    }
    problems
}
#[derive(Clone, Debug)]
enum Filter {
    Contains(String),
    ContainsInsensitive(String),
    Index(isize),
    Less(isize),
    Greater(isize),
    Even,
    Odd,
    First,
    Last,
    Parent,
    Selected,
    Header,
    Input,
    TextInput,
    Button,
    Checkbox,
    Radio,
    File,
    Password,
    Submit,
    Image,
    Reset,
    Alias(Selector),
    Never,
    NoPosition,
}
struct CustomPseudo {
    marker: String,
    filter: Filter,
    prefix: String,
}
struct CompiledSelector {
    base: Selector,
    pseudos: Vec<CustomPseudo>,
}
fn position_argument(argument: &str) -> Option<isize> {
    static PREFIX: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^[+-]?[0-9]+").unwrap());
    let digits = PREFIX.find(argument.trim_start())?.as_str();
    let number = digits.parse::<f64>().ok()?;
    number.is_finite().then_some(number as isize)
}
fn last_selector_branch(selector: &str) -> &str {
    let mut start = 0;
    let mut round = 0;
    let mut square = 0;
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in selector.char_indices() {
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
                quote = None
            }
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '[' => square += 1,
            ']' => square -= 1,
            '(' if square == 0 => round += 1,
            ')' if square == 0 => round -= 1,
            ',' if square == 0 && round == 0 => start = index + 1,
            _ => {}
        }
    }
    &selector[start..]
}
fn complete_selector_prefix(prefix: &str) -> String {
    let mut prefix = prefix.to_owned();
    if prefix.trim().is_empty()
        || prefix.ends_with(char::is_whitespace)
        || prefix.ends_with(['>', '+', '~'])
    {
        prefix.push('*');
    }
    prefix
}
fn positional_selector(prefix: &str, pseudo: &str) -> Result<String> {
    let branch = last_selector_branch(prefix);
    let mut functions: Vec<(usize, usize, &str)> = vec![];
    let mut quote = None;
    let mut square = 0;
    let mut escaped = false;
    for (index, character) in branch.char_indices() {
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
                quote = None
            }
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '[' => square += 1,
            ']' => square -= 1,
            '(' if square == 0 => {
                let start = branch[..index]
                    .rfind(':')
                    .ok_or_else(|| anyhow!("Parenthesis not matched"))?;
                functions.push((start, index + 1, &branch[start + 1..index]));
            }
            ')' if square == 0 => {
                functions.pop();
            }
            _ => {}
        }
    }
    if functions
        .iter()
        .any(|(_, _, name)| !name.eq_ignore_ascii_case("not"))
    {
        bail!("Unknown pseudo-class :{pseudo}")
    }
    let Some((first, _, _)) = functions.first() else {
        return Ok(if branch.trim().is_empty() {
            ":root".into()
        } else {
            complete_selector_prefix(branch)
        });
    };
    let outer = &branch[..*first];
    let mut selector = if outer.trim().is_empty() {
        ":root".into()
    } else {
        complete_selector_prefix(outer)
    };
    for (index, (_, start, _)) in functions.iter().enumerate() {
        let end = functions
            .get(index + 1)
            .map(|(start, _, _)| *start)
            .unwrap_or(branch.len());
        let inner = last_selector_branch(&branch[*start..end]);
        if !inner.trim().is_empty() {
            selector.push_str(&format!(":is({})", complete_selector_prefix(inner)));
        }
    }
    Ok(selector)
}
fn positional(filter: &Filter) -> bool {
    matches!(
        filter,
        Filter::Index(_)
            | Filter::Less(_)
            | Filter::Greater(_)
            | Filter::First
            | Filter::Last
            | Filter::Even
            | Filter::Odd
            | Filter::NoPosition
    )
}
fn compile_selector(selector: &str) -> Result<CompiledSelector> {
    static INEQUALITY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"\[([\w:-]+)\s*!=\s*("[^"]*"|'[^']*'|[^\]]*)\]"#).unwrap()
    });
    let normalized = INEQUALITY.replace_all(selector, ":not([$1=$2])");
    let selector = normalized.as_ref();
    let mut base = String::new();
    let mut pseudos = vec![];
    let mut index = 0;
    let mut copied = 0;
    let mut square = 0;
    let mut quote = None;
    let random = rand::random::<u64>();
    while index < selector.len() {
        let character = selector[index..].chars().next().unwrap();
        let size = character.len_utf8();
        if let Some(delimiter) = quote {
            if character == '\\' {
                index += size;
                if index < selector.len() {
                    index += selector[index..].chars().next().unwrap().len_utf8()
                }
                continue;
            }
            if character == delimiter {
                quote = None
            }
            index += size;
            continue;
        }
        if character == '\'' || character == '"' {
            quote = Some(character);
            index += size;
            continue;
        }
        if character == '[' {
            square += 1;
            index += size;
            continue;
        }
        if character == ']' {
            square -= 1;
            index += size;
            continue;
        }
        if character != ':' || square != 0 {
            index += size;
            continue;
        }
        let start = index;
        index += 1;
        let name_start = index;
        while index < selector.len()
            && (selector.as_bytes()[index].is_ascii_alphabetic()
                || b"-_".contains(&selector.as_bytes()[index]))
        {
            index += 1
        }
        let owned_name = selector[name_start..index].to_ascii_lowercase();
        let name = owned_name.as_str();
        let functional = ["contains", "icontains", "eq", "nth", "lt", "gt"].contains(&name);
        let simple = [
            "first", "last", "even", "odd", "parent", "selected", "header", "input", "text",
            "button", "checkbox", "radio", "file", "password", "submit", "image", "reset",
            "disabled", "enabled", "checked", "required", "optional", "any-link", "link",
            "visited",
        ]
        .contains(&name);
        if !functional && !simple {
            continue;
        }
        let mut argument = String::new();
        if functional {
            if selector.as_bytes().get(index) != Some(&b'(') {
                continue;
            }
            index += 1;
            let argument_start = index;
            let mut depth = 1;
            let mut argument_quote = None;
            while index < selector.len() {
                let character = selector[index..].chars().next().unwrap();
                let size = character.len_utf8();
                if character == '\\' {
                    index += size;
                    if index < selector.len() {
                        index += selector[index..].chars().next().unwrap().len_utf8()
                    }
                    continue;
                }
                if let Some(delimiter) = argument_quote {
                    if character == delimiter {
                        argument_quote = None
                    }
                } else if character == '\'' || character == '"' {
                    argument_quote = Some(character)
                } else if character == '(' {
                    depth += 1
                } else if character == ')' {
                    depth -= 1;
                    if depth == 0 {
                        argument = selector[argument_start..index].trim().to_owned();
                        index += size;
                        break;
                    }
                }
                index += size;
            }
            if depth != 0 {
                bail!("Parenthesis not matched")
            }
        }
        let filter = match name {
            "contains" => Filter::Contains(unquote_css(&argument)),
            "icontains" => Filter::ContainsInsensitive(unquote_css(&argument).to_lowercase()),
            "eq" | "nth" => position_argument(&argument)
                .map(Filter::Index)
                .unwrap_or(Filter::NoPosition),
            "lt" => position_argument(&argument)
                .map(Filter::Less)
                .unwrap_or(Filter::NoPosition),
            "gt" => position_argument(&argument)
                .map(Filter::Greater)
                .unwrap_or(Filter::NoPosition),
            "first" => Filter::First,
            "last" => Filter::Last,
            "even" => Filter::Even,
            "odd" => Filter::Odd,
            "parent" => Filter::Parent,
            "selected" => Filter::Selected,
            "header" => Filter::Header,
            "input" => Filter::Input,
            "text" => Filter::TextInput,
            "button" => Filter::Button,
            "checkbox" => Filter::Checkbox,
            "radio" => Filter::Radio,
            "file" => Filter::File,
            "password" => Filter::Password,
            "submit" => Filter::Submit,
            "image" => Filter::Image,
            "reset" => Filter::Reset,
            "visited" => Filter::Never,
            "disabled" | "enabled" | "checked" | "required" | "optional" | "any-link" | "link" => {
                let disabled=":is(:is(button,input,select,textarea,optgroup,option)[disabled],optgroup[disabled]>option,fieldset[disabled]:not(fieldset[disabled] legend:first-of-type *))";
                let selected="option:is([selected],select:not([multiple]):not(:has(>option[selected]))>:first-of-type)";
                let alias = match name {
                    "disabled" => disabled.into(),
                    "enabled" => format!(":not({disabled})"),
                    "checked" => format!(
                        ":is(:is(input[type=radio],input[type=checkbox])[checked],{selected})"
                    ),
                    "required" => ":is(input,select,textarea)[required]".into(),
                    "optional" => ":is(input,select,textarea):not([required])".into(),
                    _ => ":is(a,area,link)[href]".into(),
                };
                Filter::Alias(Selector::parse(&alias).expect("constant css-select alias"))
            }
            _ => unreachable!(),
        };
        base.push_str(&selector[copied..start]);
        let marker = format!("data-seo-custom-{random:016x}-{}", pseudos.len());
        let prefix = if positional(&filter) {
            let branch = last_selector_branch(&base);
            if branch
                .trim_start()
                .to_ascii_lowercase()
                .starts_with(":not(")
            {
                let start = base.len() - branch.trim_start().len();
                base.insert_str(start, ":root");
            }
            positional_selector(&base, name)?
        } else {
            base.clone()
        };
        base.push_str(&format!("[{marker}]"));
        pseudos.push(CustomPseudo {
            marker,
            filter,
            prefix,
        });
        copied = index;
    }
    base.push_str(&selector[copied..]);
    let base = Selector::parse(&base).map_err(|error| anyhow!("{error:?}"))?;
    Ok(CompiledSelector { base, pseudos })
}
fn unquote_css(argument: &str) -> String {
    let argument = if argument.len() >= 2
        && ((argument.starts_with('"') && argument.ends_with('"'))
            || (argument.starts_with('\'') && argument.ends_with('\'')))
    {
        &argument[1..argument.len() - 1]
    } else {
        argument
    };
    let mut result = String::new();
    let mut characters = argument.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\\' {
            result.push(character);
            continue;
        }
        let mut hex = String::new();
        while characters
            .peek()
            .is_some_and(|character| character.is_ascii_hexdigit())
            && hex.len() < 6
        {
            hex.push(characters.next().unwrap());
        }
        if !hex.is_empty() {
            if let Some(character) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                result.push(character)
            }
            if characters
                .peek()
                .is_some_and(|character| character.is_whitespace())
            {
                characters.next();
            }
        } else if let Some(character) = characters.next() {
            result.push(character)
        }
    }
    result
}
fn matches_filter(filter: &Filter, index: usize, count: usize, element: ElementRef<'_>) -> bool {
    let index_i = index as isize;
    let count_i = count as isize;
    let value = element.value();
    match filter {
        Filter::Contains(text) => element.text().collect::<String>().contains(text),
        Filter::ContainsInsensitive(text) => element
            .text()
            .collect::<String>()
            .to_lowercase()
            .contains(text),
        Filter::Index(position) => {
            position.unsigned_abs() < count
                && index_i
                    == if *position < 0 {
                        count_i + position
                    } else {
                        *position
                    }
        }
        Filter::Less(position) => *position < 0 || index_i < *position,
        Filter::Greater(position) => {
            let start = position.saturating_add(1);
            index_i
                >= if start < 0 {
                    (count_i + start).max(0)
                } else {
                    start
                }
        }
        Filter::First => index == 0,
        Filter::Last => index + 1 == count,
        Filter::Even => index.is_multiple_of(2),
        Filter::Odd => !index.is_multiple_of(2),
        Filter::Parent => element.children().any(|node| {
            node.value().is_element() || node.value().as_text().is_some_and(|text| !text.is_empty())
        }),
        Filter::Selected => {
            static SELECTED: LazyLock<Selector> = LazyLock::new(|| {
                Selector::parse("option:is([selected],select:not([multiple]):not(:has(>option[selected]))>:first-of-type)").unwrap()
            });
            SELECTED.matches(&element)
        }
        Filter::Header => ["h1", "h2", "h3", "h4", "h5", "h6"].contains(&value.name()),
        Filter::Input => ["input", "textarea", "select", "button"].contains(&value.name()),
        Filter::TextInput => {
            value.name() == "input"
                && value
                    .attr("type")
                    .is_none_or(|kind| kind.is_empty() || kind.eq_ignore_ascii_case("text"))
        }
        Filter::Button => {
            value.name() == "button"
                || (value.name() == "input"
                    && value
                        .attr("type")
                        .is_some_and(|kind| kind.eq_ignore_ascii_case("button")))
        }
        Filter::Alias(selector) => selector.matches(&element),
        Filter::Never | Filter::NoPosition => false,
        other => {
            let kind = match other {
                Filter::Checkbox => "checkbox",
                Filter::Radio => "radio",
                Filter::File => "file",
                Filter::Password => "password",
                Filter::Submit => "submit",
                Filter::Image => "image",
                Filter::Reset => "reset",
                _ => "",
            };
            value
                .attr("type")
                .is_some_and(|value| value.eq_ignore_ascii_case(kind))
        }
    }
}
fn select_custom<'a>(context: &'a Context, selector: &str) -> Result<Vec<ElementRef<'a>>> {
    let compiled = compile_selector(selector)?;
    if compiled.pseudos.is_empty() {
        return Ok(context.document.select(&compiled.base).collect());
    }
    let mut document = context.document.clone();
    for pseudo in compiled.pseudos {
        let candidate = if positional(&pseudo.filter) {
            Selector::parse(&pseudo.prefix).map_err(|error| anyhow!("{error:?}"))?
        } else {
            Selector::parse("*").unwrap()
        };
        let elements: Vec<_> = document.select(&candidate).collect();
        let selected: Vec<_> = elements
            .iter()
            .enumerate()
            .filter(|(index, element)| {
                matches_filter(&pseudo.filter, *index, elements.len(), **element)
            })
            .map(|(_, element)| element.id())
            .collect();
        for id in selected {
            if let Some(mut node) = document.tree.get_mut(id) {
                if let scraper::Node::Element(element) = node.value() {
                    let mut name = element.name.clone();
                    name.local = pseudo.marker.as_str().into();
                    name.ns = "".into();
                    name.prefix = None;
                    element.attrs.extend(std::iter::once((name, "".into())));
                    element
                        .attrs
                        .sort_unstable_by(|left, right| left.0.cmp(&right.0));
                }
            }
        }
    }
    Ok(document
        .select(&compiled.base)
        .filter_map(|element| {
            context
                .document
                .tree
                .get(element.id())
                .and_then(ElementRef::wrap)
        })
        .collect())
}
#[derive(Clone, Debug)]
pub struct CustomRunner {
    searches: Vec<Value>,
    extractions: Vec<Value>,
    results: Value,
}
impl CustomRunner {
    pub fn new(config: &Value) -> Result<Self> {
        let problems = custom_config_problems(config);
        if !problems.is_empty() {
            bail!(
                "{}",
                problems
                    .iter()
                    .map(|problem| format!("{}: {}", problem.path, problem.message))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        }
        let searches: Vec<_> = config["search"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|search| {
                let mut search = search.clone();
                for (key, value) in [
                    ("where", json!("text")),
                    ("match", json!("literal")),
                    ("expect", json!("present")),
                    ("severity", json!("warn")),
                    ("fail_ci", json!(false)),
                ] {
                    if search[key].is_null() {
                        search[key] = value;
                    }
                }
                search
            })
            .collect();
        let extractions = config["extract"].as_array().cloned().unwrap_or_default();
        let search_results:Vec<_>=searches.iter().map(|search|json!({"name":search["name"],"expect":search["expect"],"severity":search["severity"],"failCi":search["fail_ci"],"checked":0,"failing":0,"stopped":0,"failingPages":[],"stoppedPages":[]})).collect();
        let extract_results: Vec<_> = extractions
            .iter()
            .map(|entry| json!({"name":entry["name"],"pages":[]}))
            .collect();
        Ok(Self {
            searches,
            extractions,
            results: json!({"searches":search_results,"extractions":extract_results}),
        })
    }
    pub fn empty(&self) -> bool {
        self.searches.is_empty() && self.extractions.is_empty()
    }
    pub fn results(&self) -> Value {
        self.results.clone()
    }
    pub fn run_page(&mut self, context: &Context) {
        for (index, search) in self.searches.iter().enumerate() {
            let scope = js_string(&search["scope"]);
            let scoped = if js_truthy(&search["scope"]) {
                if search["match"] == "regex" {
                    regex_test(&scope, context.url.path())
                } else {
                    Some(context.url.path().starts_with(&scope))
                }
            } else {
                Some(true)
            };
            let result = &mut self.results["searches"][index];
            if scoped == Some(false) {
                continue;
            }
            if scoped.is_none() {
                increment(result, "stopped");
                listed_page(result, "stoppedPages", context.url.as_str());
                continue;
            }
            increment(result, "checked");
            if let Some(hit) = found(search, context) {
                let passes = if search["expect"] == "present" {
                    hit
                } else {
                    !hit
                };
                if !passes {
                    increment(result, "failing");
                    listed_page(result, "failingPages", context.url.as_str());
                }
            } else {
                increment(result, "stopped");
                listed_page(result, "stoppedPages", context.url.as_str());
            }
        }
        for (index, spec) in self.extractions.iter().enumerate() {
            let Ok(elements) = select_custom(context, spec["selector"].as_str().unwrap_or(""))
            else {
                continue;
            };
            let multiple = js_truthy(&spec["multiple"]);
            let values: Vec<_> = elements
                .into_iter()
                .take(if multiple { usize::MAX } else { 1 })
                .map(|element| {
                    let raw = if let Some(attribute) = spec["attribute"]
                        .as_str()
                        .filter(|attribute| !attribute.is_empty())
                    {
                        element.value().attr(attribute).unwrap_or("").to_owned()
                    } else {
                        element.text().collect::<String>()
                    };
                    clean_value(&raw)
                })
                .filter(|value| !value.is_empty())
                .collect();
            if !values.is_empty() {
                self.results["extractions"][index]["pages"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"url":context.url.as_str(),"values":values}));
            }
        }
    }
}
fn increment(value: &mut Value, key: &str) {
    value[key] = json!(value[key].as_u64().unwrap_or(0) + 1)
}
fn listed_page(value: &mut Value, key: &str, url: &str) {
    let pages = value[key].as_array_mut().unwrap();
    if pages.len() < LISTED_PAGES {
        pages.push(json!(url));
    }
}
fn found(search: &Value, context: &Context) -> Option<bool> {
    let pattern = js_string(&search["text"]);
    let check = |subject: &str| {
        if search["match"] == "regex" {
            regex_test(&pattern, subject)
        } else {
            Some(subject.contains(&pattern))
        }
    };
    if search["where"] == "selector" {
        let matches = select_custom(context, search["selector"].as_str().unwrap_or("")).ok()?;
        if !js_truthy(&search["text"]) {
            return Some(!matches.is_empty());
        }
        for element in matches {
            let hit = check(&element.text().collect::<String>());
            if hit != Some(false) {
                return hit;
            }
        }
        Some(false)
    } else {
        let subject = match search["where"].as_str().unwrap_or("text") {
            "html" => context.html.clone(),
            "head" => context
                .select("head")
                .first()
                .map(ElementRef::inner_html)
                .unwrap_or_default(),
            "body" => context
                .select("body")
                .first()
                .map(ElementRef::inner_html)
                .unwrap_or_default(),
            _ => context
                .select("body")
                .iter()
                .map(|element| element.text().collect::<String>())
                .collect(),
        };
        check(&subject)
    }
}
pub fn clean_value(raw: &str) -> String {
    raw.chars()
        .map(|character| {
            if character <= '\u{001f}'
                || ('\u{007f}'..='\u{009f}').contains(&character)
                || character == '\u{feff}'
            {
                ' '
            } else {
                character
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
