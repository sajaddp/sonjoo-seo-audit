//! Native ports of the upstream image, link, performance and security rules.
use super::graph_store::GraphStore;
use crate::context::{Context, anchor_text, has_link_rel, image_source};
use crate::rules::{compiled_regex, fail, not_measured, pass, text, warn};
use rusqlite::{OptionalExtension, params};
use scraper::{ElementRef, Selector};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;
use url::Url;

fn re(p: &str, s: &str) -> bool {
    compiled_regex(p).is_match(s)
}
fn len(s: &str) -> usize {
    s.encode_utf16().count()
}
fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
fn select<'a>(e: ElementRef<'a>, s: &str) -> Vec<ElementRef<'a>> {
    Selector::parse(s)
        .map(|s| e.select(&s).collect())
        .unwrap_or_default()
}
fn has_inline_code_marker(code: &str, marker: &str) -> bool {
    let pattern = format!(
        r#"//[^\r\n]*|/\*(?s:.*?)\*/|"(?:[^"\\]|\\(?s:.))*"|'(?:[^'\\]|\\(?s:.))*'|`(?:[^`\\]|\\(?s:.))*`|(?P<marker>{marker})"#,
    );
    compiled_regex(&pattern)
        .captures_iter(code)
        .any(|captures| captures.name("marker").is_some())
}
fn is_javascript(element: ElementRef<'_>) -> bool {
    let script_type = element.value().attr("type").unwrap_or("").trim();
    matches!(
        script_type.to_ascii_lowercase().as_str(),
        "" | "module"
            | "application/ecmascript"
            | "application/javascript"
            | "application/x-ecmascript"
            | "application/x-javascript"
            | "text/ecmascript"
            | "text/javascript"
            | "text/javascript1.0"
            | "text/javascript1.1"
            | "text/javascript1.2"
            | "text/javascript1.3"
            | "text/javascript1.4"
            | "text/javascript1.5"
            | "text/jscript"
            | "text/livescript"
            | "text/x-ecmascript"
            | "text/x-javascript"
    )
}
fn n(s: Option<&String>) -> i64 {
    s.and_then(|s| {
        compiled_regex(r"^\s*([+-]?\d+)")
            .captures(s)
            .and_then(|c| c[1].parse().ok())
    })
    .unwrap_or(0)
}
fn obj_img(src: &str, width: &Option<String>, height: &Option<String>) -> Value {
    let mut d = json!({"src":src});
    if let Some(w) = width {
        d["width"] = json!(w)
    }
    if let Some(h) = height {
        d["height"] = json!(h)
    }
    d
}
fn emit(id: &str, status: &str, m: impl Into<String>, d: Value) -> Value {
    let m = m.into();
    match status {
        "fail" => fail(id, m, d),
        "warn" => warn(id, m, d),
        _ => pass(id, m, d),
    }
}

pub fn run(c: &Context) -> Vec<Value> {
    run_filtered(c, &[])
}
/// Execute only requested categories, so unrelated categories make no network probes.
pub fn run_filtered(c: &Context, categories: &[String]) -> Vec<Value> {
    run_for_site(c, categories, false)
}

pub(crate) fn run_for_site(c: &Context, categories: &[String], staging: bool) -> Vec<Value> {
    let enabled = |id: &str| categories.is_empty() || categories.iter().any(|v| v == id);
    let mut r = Vec::new();
    if enabled("images") {
        r.extend(images(c));
    }
    if enabled("links") {
        r.extend(links(c, staging));
    }
    if enabled("perf") {
        r.extend(perf(c));
    }
    if enabled("security") {
        r.extend(security(c));
    }
    // JavaScript JSON.stringify writes integral numbers without a decimal suffix.
    for row in &mut r {
        normalize_numbers(row);
    }
    r
}
fn normalize_numbers(value: &mut Value) {
    match value {
        Value::Array(values) => {
            for v in values {
                normalize_numbers(v);
            }
        }
        Value::Object(values) => {
            for v in values.values_mut() {
                normalize_numbers(v);
            }
        }
        Value::Number(n) if n.is_f64() => {
            if let Some(x) = n.as_f64()
                && x.fract() == 0.0
                && x >= i64::MIN as f64
                && x < i64::MAX as f64
            {
                *value = json!(x as i64);
            }
        }
        _ => {}
    }
}

fn images(c: &Context) -> Vec<Value> {
    let mut r = vec![];
    let imgs = &c.images;
    let total = imgs.len();
    for id in [
        "images-alt-present",
        "images-dimensions",
        "images-lazy-loading",
        "images-modern-format",
        "images-size",
        "images-responsive",
        "images-broken",
        "images-filename-quality",
    ] {
        if total == 0 {
            r.push(pass(id, "No images found on page", json!({"imageCount":0})));
        }
    }
    if total > 0 {
        let missing: Vec<_> = imgs.iter().filter(|i| !i.has_alt).collect();
        r.push(if missing.is_empty(){pass("images-alt-present",format!("All {total} image(s) have alt attributes"),json!({"totalImages":total}))}else{fail("images-alt-present",format!("Found {} image(s) missing alt attribute ({:.1}% of images)",missing.len(),missing.len()as f64/total as f64*100.),json!({"missingCount":missing.len(),"totalImages":total,"missingAltImages":missing.iter().take(10).map(|i|json!({"src":i.src})).collect::<Vec<_>>(),"suggestion":"Add descriptive alt text to all images for accessibility and SEO benefits"}))});
        let dims: Vec<_> = imgs
            .iter()
            .filter_map(|i| {
                let positive_dimension = |dimension: Option<&String>| {
                    dimension.is_some_and(|s| {
                        let value = s.trim();
                        !value.is_empty()
                            && value.bytes().all(|byte| byte.is_ascii_digit())
                            && value.bytes().any(|byte| byte != b'0')
                    })
                };
                let w = positive_dimension(i.width.as_ref());
                let h = positive_dimension(i.height.as_ref());
                if w && h {
                    None
                } else {
                    Some(json!({"src":i.src,"hasWidth":w,"hasHeight":h}))
                }
            })
            .collect();
        r.push(if dims.is_empty(){pass("images-dimensions",format!("All {total} image(s) have width and height attributes"),json!({"totalImages":total}))}else{warn("images-dimensions",format!("Found {} image(s) missing width and/or height attributes ({:.1}% of images)",dims.len(),dims.len()as f64/total as f64*100.),json!({"issueCount":dims.len(),"totalImages":total,"missingBothCount":dims.iter().filter(|d|d["hasWidth"]==false&&d["hasHeight"]==false).count(),"missingWidthOnlyCount":dims.iter().filter(|d|d["hasWidth"]==false&&d["hasHeight"]==true).count(),"missingHeightOnlyCount":dims.iter().filter(|d|d["hasWidth"]==true&&d["hasHeight"]==false).count(),"images":dims.iter().take(10).collect::<Vec<_>>(),"suggestion":"Add explicit width and height attributes to images to prevent Cumulative Layout Shift (CLS)"}))});
        let below: Vec<_> = imgs.iter().skip(3).collect();
        let notlazy: Vec<_> = below.iter().filter(|i| !i.is_lazy_loaded).collect();
        r.push(if below.is_empty(){pass("images-lazy-loading",format!("Found {total} image(s). The rule starts at the fourth image."),json!({"totalImages":total,"aboveFoldThreshold":3}))}else if notlazy.is_empty(){pass("images-lazy-loading",format!("All {} image(s) after the first three have lazy-loading indicators",below.len()),json!({"belowFoldCount":below.len(),"totalImages":total}))}else{warn("images-lazy-loading",format!("Found {} image(s) after the first three without lazy-loading indicators ({:.1}%)",notlazy.len(),notlazy.len()as f64/below.len()as f64*100.),json!({"notLazyLoadedCount":notlazy.len(),"belowFoldCount":below.len(),"totalImages":total,"images":notlazy.iter().take(10).map(|i|json!({"src":i.src})).collect::<Vec<_>>(),"suggestion":"Consider loading=\"lazy\" for noncritical images after confirming they appear outside the initial viewport"}))});
        let mut stats = serde_json::Map::new();
        let mut legacy = vec![];
        let mut modern = vec![];
        for i in imgs {
            let clean = i.src.split(['?', '#']).next().unwrap_or("");
            if let Some((_, ext)) = clean.rsplit_once('.') {
                let ext = ext.to_lowercase();
                let count = stats.get(&ext).and_then(Value::as_u64).unwrap_or(0) + 1;
                stats.insert(ext.clone(), json!(count));
                if ["jpg", "jpeg", "png", "gif", "bmp"].contains(&ext.as_str()) {
                    legacy.push(json!({"src":i.src,"format":ext}));
                } else if ["webp", "avif", "svg"].contains(&ext.as_str()) {
                    modern.push(json!({"src":i.src,"format":ext}));
                }
            }
        }
        let pics = c.count("picture");
        let sources = c.count("picture source[type*=\"webp\"], picture source[type*=\"avif\"]");
        let pct = if legacy.len() + modern.len() > 0 {
            format!(
                "{:.1}",
                modern.len() as f64 / (legacy.len() + modern.len()) as f64 * 100.
            )
        } else {
            "0".into()
        };
        r.push(if modern.is_empty()&&!legacy.is_empty()&&sources==0{warn("images-modern-format","No modern image formats detected (0% WebP/AVIF usage)",json!({"legacyImageCount":legacy.len(),"modernImageCount":0,"pictureElements":pics,"formatBreakdown":stats,"legacyImages":legacy.iter().take(10).collect::<Vec<_>>(),"suggestion":"Convert images to WebP or AVIF format for 25-50% smaller file sizes"}))}else if !legacy.is_empty()&&(!modern.is_empty()||sources>0){warn("images-modern-format",format!("Partial modern format adoption ({pct}% WebP/AVIF)"),json!({"legacyImageCount":legacy.len(),"modernImageCount":modern.len(),"pictureElements":pics,"pictureSourcesWithModernFormats":sources,"formatBreakdown":stats,"suggestion":"Consider converting remaining legacy images to WebP or AVIF"}))}else{pass("images-modern-format",format!("Good modern format usage ({pct}% WebP/AVIF/SVG)"),json!({"modernImageCount":modern.len(),"totalImages":total,"pictureElements":pics,"formatBreakdown":stats}))});
        let mut large = vec![];
        for i in imgs {
            let src = i.src.to_lowercase();
            let mut reason = String::new();
            for k in [
                "hero",
                "banner",
                "background",
                "full-width",
                "fullwidth",
                "cover",
                "large",
                "big",
                "hd",
                "4k",
                "2x",
                "3x",
                "retina",
            ] {
                if src.contains(k) {
                    reason = format!("Filename suggests large image (contains \"{k}\")");
                    break;
                }
            }
            if reason.is_empty() {
                let (w, h) = (n(i.width.as_ref()), n(i.height.as_ref()));
                if w >= 2000 || h >= 2000 {
                    reason = format!("Large dimensions ({w}x{h}px)");
                } else if w * h >= 2_000_000 {
                    reason = format!("High pixel count ({:.1} megapixels)", (w * h) as f64 / 1e6);
                }
            }
            if reason.is_empty()
                && ["original", "raw", "uncompressed"]
                    .iter()
                    .any(|s| src.contains(s))
            {
                reason = "Filename suggests unoptimized image".into()
            }
            if !reason.is_empty() {
                let mut d = obj_img(&i.src, &i.width, &i.height);
                d["reason"] = json!(reason);
                large.push(d);
            }
        }
        r.push(if large.is_empty(){pass("images-size",format!("No obviously oversized images detected among {total} image(s)"),json!({"totalImages":total,"maxRecommendedSizeKB":200,"note":"This is a heuristic check. Use browser DevTools to verify actual file sizes."}))}else{warn("images-size",format!("Found {} potentially oversized image(s) (may exceed 200KB)",large.len()),json!({"potentiallyOversizedCount":large.len(),"totalImages":total,"maxRecommendedSizeKB":200,"images":large.iter().take(10).collect::<Vec<_>>(),"suggestion":"Optimize large images using compression, resizing, or modern formats (WebP/AVIF)","note":"File sizes are estimated based on image attributes and filenames. Use browser DevTools for actual sizes."}))});
        let srcsets = c.count("img[srcset]");
        let sizes = c.count("img[sizes]");
        let document_url = c.document_url();
        let non: Vec<_> = c
            .select("img")
            .into_iter()
            .filter_map(|image| {
                let source = image_source(image, &document_url)?;
                let attrs = image.value();
                let in_picture = image
                    .parent()
                    .and_then(ElementRef::wrap)
                    .is_some_and(|parent| {
                        parent.value().name() == "picture"
                            && select(parent, "source[srcset]").iter().any(|source| {
                                source
                                    .value()
                                    .attr("srcset")
                                    .is_some_and(|value| !value.trim().is_empty())
                            })
                    });
                let has_srcset = attrs
                    .attr("srcset")
                    .is_some_and(|value| !value.trim().is_empty());
                let width = attrs.attr("width").map(str::to_owned);
                let height = attrs.attr("height").map(str::to_owned);
                let (w, h) = (n(width.as_ref()), n(height.as_ref()));
                (!in_picture && !has_srcset && (w >= 300 || h >= 300 || (w == 0 && h == 0)))
                    .then(|| obj_img(&source, &width, &height))
            })
            .collect();
        r.push(if non.is_empty(){pass("images-responsive",format!("Good responsive image usage ({pics} picture element(s), {srcsets} srcset attribute(s))"),json!({"totalImages":total,"pictureElements":pics,"imagesWithSrcset":srcsets,"imagesWithSizes":sizes,"sourceElements":c.count("picture source")}))}else if pics+srcsets==0{warn("images-responsive",format!("No responsive image techniques detected ({:.1}% of images could benefit)",non.len()as f64/total as f64*100.),json!({"nonResponsiveCount":non.len(),"totalImages":total,"pictureElements":0,"imagesWithSrcset":0,"images":non.iter().take(10).collect::<Vec<_>>(),"suggestion":"Use srcset attribute or picture element to serve appropriately sized images for different screen sizes"}))}else{warn("images-responsive",format!("Found {} image(s) not using responsive techniques ({:.1}%)",non.len(),non.len()as f64/total as f64*100.),json!({"nonResponsiveCount":non.len(),"totalImages":total,"pictureElements":pics,"imagesWithSrcset":srcsets,"imagesWithSizes":sizes,"images":non.iter().take(10).collect::<Vec<_>>(),"suggestion":"Consider adding srcset or picture element for larger images to improve performance on various devices"}))});
        if c.rule_enabled("images-broken") {
            let mut broken = Vec::new();
            let mut unchecked = Vec::new();
            let mut checked = 0;
            let mut verified = Vec::new();
            for image in imgs.iter().take(20) {
                match c.fetch_status(&image.src) {
                    Ok(response) if matches!(response.status, 404 | 410) => {
                        checked += 1;
                        broken.push(json!({"src":image.src,"status":response.status}));
                    }
                    Ok(response) if (200..300).contains(&response.status) => {
                        checked += 1;
                        if response.status == 200
                            && response.url.origin() == c.url.origin()
                            && response
                                .headers
                                .get("content-type")
                                .is_some_and(|t| t.to_ascii_lowercase().starts_with("image/"))
                            && response.url.as_str().len() < 2048
                        {
                            verified.push(response.url.to_string());
                        }
                    }
                    Ok(_) | Err(_) => unchecked.push(&image.src),
                }
            }
            let mut details = json!({"checkedCount":checked,"totalImages":total});
            if !verified.is_empty() {
                details["verifiedImages"] = json!(verified);
            }
            if total > 20 {
                details["note"] = json!("Only the first 20 images were sampled");
            }
            if !unchecked.is_empty() {
                details["uncheckedCount"] = json!(unchecked.len());
                details["uncheckedImages"] = json!(unchecked.iter().take(10).collect::<Vec<_>>());
            }
            r.push(if !broken.is_empty() {
                details["brokenCount"] = json!(broken.len());
                details["brokenImages"] = json!(broken.iter().take(10).collect::<Vec<_>>());
                details["suggestion"] = json!("Fix or remove broken image references");
                fail(
                    "images-broken",
                    format!("Found {} broken image(s) (404/410 errors)", broken.len()),
                    details,
                )
            } else if checked < total {
                let message = if unchecked.is_empty() {
                    format!("Could not verify {} of {total} image(s)", total - checked)
                } else {
                    format!("Could not verify {} sampled image(s)", unchecked.len())
                };
                not_measured("images-broken", message, details, "could-not-verify")
            } else {
                pass(
                    "images-broken",
                    format!("All {checked} checked image(s) are accessible"),
                    details,
                )
            });
        }
        let mut poor = vec![];
        for i in imgs {
            let path = Url::parse(&i.src)
                .ok()
                .map(|u| u.path().to_string())
                .unwrap_or_else(|| i.src.clone());
            let f = path.rsplit('/').next().unwrap_or("");
            let reason = if f.is_empty() {
                Some("Empty filename")
            } else if re(
                r"(?i)^(IMG[_-]?\d+|DSC[_-]?\d+|DCIM[_-]?\d+|image\d*\.(jpg|png|gif|webp|avif)|photo\d*\.(jpg|png|gif|webp|avif)|screenshot[_-]?\d*|untitled|unnamed|\d+\.(jpg|png|gif|webp|avif)|[a-f0-9]{32}\.|[a-f0-9-]{36}\.)",
                f,
            ) {
                Some("Non-descriptive filename pattern")
            } else if len(f.rsplit_once('.').map(|(n, _)| n).unwrap_or(f)) < 3 {
                Some("Filename too short")
            } else {
                None
            };
            if let Some(reason) = reason {
                poor.push(json!({"src":i.src,"filename":f,"issue":reason}));
            }
        }
        r.push(if poor.is_empty(){pass("images-filename-quality",format!("All {total} image(s) have descriptive filenames"),json!({"totalImages":total}))}else{warn("images-filename-quality",format!("Found {} image(s) with non-descriptive filenames ({:.1}%)",poor.len(),poor.len()as f64/total as f64*100.),json!({"poorFilenameCount":poor.len(),"totalImages":total,"images":poor.iter().take(10).collect::<Vec<_>>(),"suggestion":"Use descriptive filenames like \"red-running-shoes.jpg\" instead of \"IMG_001.jpg\""}))});
    }
    let english = crate::context::english_document(&c.document);
    let withalt: Vec<_> = imgs.iter().filter(|i| i.has_alt).collect();
    let mut issues = vec![];
    for i in &withalt {
        let alt = crate::context::fold_text(i.alt.trim());
        if alt.is_empty() {
            continue;
        }
        let l = alt.graphemes(true).count();
        let mut shown = i.alt.clone();
        let issue = if english && alt.is_ascii() && l < 5 {
            format!("Alt text too short ({l} chars, minimum 5)")
        } else if l > 125 {
            shown = format!("{}...", cut(&i.alt, 50));
            format!("Alt text too long ({l} chars, recommended max 125)")
        } else if english
            && [
                "image",
                "picture",
                "photo",
                "img",
                "pic",
                "graphic",
                "icon",
                "logo",
                "banner",
                "untitled",
                "screenshot",
                "screen shot",
                "placeholder",
                "test",
                "undefined",
                "null",
                "none",
                "blank",
                "spacer",
                ".",
                "-",
                "_",
            ]
            .iter()
            .any(|s| alt == *s || alt.starts_with(&format!("{s} ")))
        {
            "Generic or non-descriptive alt text".into()
        } else if re(r"(?i)^(img|dsc|pic|photo|image|screenshot)[_-]?\d+", &alt) {
            "Alt text appears to be a file name".into()
        } else {
            let words: Vec<_> = if english {
                alt.unicode_words().collect()
            } else {
                Vec::new()
            };
            let mut counts = HashMap::new();
            for w in &words {
                if len(w) > 2 {
                    *counts.entry(*w).or_insert(0) += 1;
                }
            }
            if words.len() > 5 && counts.values().any(|n| *n > 3) {
                "Alt text may contain keyword stuffing".into()
            } else {
                String::new()
            }
        };
        if !issue.is_empty() {
            issues.push(json!({"src":i.src,"alt":shown,"issue":issue}));
        }
    }
    r.push(if withalt.is_empty(){pass("images-alt-quality","No images with alt attributes to evaluate",json!({"imageCount":0}))}else if issues.is_empty() && !english && withalt.iter().any(|i| !i.alt.trim().is_empty()){not_measured("images-alt-quality","The available alt-text wording heuristic requires English; presence and length are reported separately",json!({"totalImagesWithAlt":withalt.len()}),"could-not-verify")}else if issues.is_empty(){pass("images-alt-quality",format!("No supported quality indicators flagged among {} image(s) with alt attributes",withalt.len()),json!({"totalImagesWithAlt":withalt.len()}))}else{warn("images-alt-quality",format!("Found {} image(s) with low-quality alt text ({:.1}% of images with alt)",issues.len(),issues.len()as f64/withalt.len()as f64*100.),json!({"issueCount":issues.len(),"totalImagesWithAlt":withalt.len(),"issues":issues.iter().take(10).collect::<Vec<_>>(),"suggestion":"Write descriptive alt text that explains the content and context of each image"}))});
    let withtext: Vec<_> = withalt
        .iter()
        .filter(|i| !i.alt.trim().is_empty())
        .collect();
    let long:Vec<_>=withtext.iter().filter(|i|i.alt.trim().graphemes(true).count()>125).map(|i|json!({"src":i.src,"alt":format!("{}...",i.alt.graphemes(true).take(60).collect::<String>()),"length":i.alt.trim().graphemes(true).count(),"severity":if i.alt.trim().graphemes(true).count()>250{"excessive"}else{"long"}})).collect();
    let excessive = long.iter().filter(|v| v["severity"] == "excessive").count();
    r.push(if withtext.is_empty(){pass("images-alt-length","No images with alt text to evaluate for length",json!({"imageCount":0}))}else if long.is_empty(){pass("images-alt-length",format!("All {} image(s) have alt text within the recommended length (125 chars)",withtext.len()),json!({"totalImagesWithAlt":withtext.len(),"maxRecommended":125}))}else if excessive>0{fail("images-alt-length",format!("Found {excessive} image(s) with excessively long alt text (over 250 chars)"),json!({"totalImagesWithAlt":withtext.len(),"excessiveCount":excessive,"longCount":long.len()-excessive,"issues":long.iter().take(10).collect::<Vec<_>>(),"recommendation":"Keep alt text concise and provide extra detail in a visible description or figcaption"}))}else{warn("images-alt-length",format!("Found {} image(s) with long alt text (125-250 chars)",long.len()),json!({"totalImagesWithAlt":withtext.len(),"longCount":long.len(),"issues":long.iter().take(10).collect::<Vec<_>>(),"recommendation":"Aim for alt text under 125 characters for optimal screen reader and SEO performance"}))});
    let all_figures = c.select("figure");
    let figures: Vec<_> = all_figures
        .iter()
        .copied()
        .filter(|figure| {
            select(*figure, "img").iter().any(|image| {
                image
                    .ancestors()
                    .filter_map(ElementRef::wrap)
                    .find(|parent| parent.value().name() == "figure")
                    == Some(*figure)
            })
        })
        .collect();
    let no_caption = figures
        .iter()
        .filter(|figure| {
            !figure
                .child_elements()
                .any(|child| child.value().name() == "figcaption" && !text(child).is_empty())
        })
        .count();
    r.push(if figures.is_empty() {
        pass("images-figure-captions", if all_figures.is_empty() { "No figure elements found on page" } else { "No image figure elements found on page" }, json!({"figureCount":0}))
    } else if no_caption == 0 {
        pass("images-figure-captions", format!("All {} figure element(s) have proper figcaption", figures.len()), json!({"totalFigures":figures.len()}))
    } else {
        warn("images-figure-captions", format!("{no_caption} figure(s) missing nonempty figcaption"), json!({"totalFigures":figures.len(),"withoutCaptions":no_caption,"suggestion":"Add figcaption elements to describe figure content for accessibility"}))
    });
    let svgs = c.select("svg");
    let totalbytes: usize = svgs.iter().map(|e| e.html().len()).sum();
    let large: Vec<_> = svgs.iter().filter(|e| e.html().len() > 5120).collect();
    let largebytes: usize = large.iter().map(|e| e.html().len()).sum();
    r.push(if svgs.is_empty(){pass("images-inline-svg-size","No inline SVGs found on page",json!({"svgCount":0}))}else if large.is_empty(){pass("images-inline-svg-size",format!("All {} inline SVG(s) are appropriately sized ({:.1}KB total)",svgs.len(),totalbytes as f64/1024.),json!({"svgCount":svgs.len(),"totalSizeKB":format!("{:.1}",totalbytes as f64/1024.),"maxRecommendedKB":5}))}else{warn("images-inline-svg-size",format!("Found {} large inline SVG(s) (>5KB each, {:.1}KB total)",large.len(),largebytes as f64/1024.),json!({"largeSvgCount":large.len(),"totalSvgCount":svgs.len(),"totalSvgBytesKB":format!("{:.1}",totalbytes as f64/1024.),"largeSvgs":large.iter().take(5).map(|e|json!({"sizeKB":format!("{:.1}",e.html().len()as f64/1024.),"hasViewBox":e.value().attr("viewBox").is_some()||e.value().attr("viewbox").is_some(),"snippet":cut(&e.html(),100)})).collect::<Vec<_>>(),"suggestion":"Move large SVGs to external files for better caching and smaller HTML payload"}))});
    let pics = c.select("picture");
    let noimg = pics
        .iter()
        .filter(|e| {
            !e.child_elements()
                .any(|child| child.value().name() == "img")
        })
        .count();
    let nosrc = pics
        .iter()
        .filter(|e| {
            !e.child_elements()
                .any(|child| child.value().name() == "source")
        })
        .count();
    let mut issues = vec![];
    if noimg > 0 {
        issues.push(format!("{noimg} picture element(s) missing img fallback"))
    }
    if nosrc > 0 {
        issues.push(format!(
            "{nosrc} picture element(s) without source elements"
        ))
    }
    r.push(if pics.is_empty(){pass("images-picture-element","No picture elements found on page",json!({"pictureCount":0}))}else if noimg>0{fail("images-picture-element",issues.join("; "),json!({"totalPictures":pics.len(),"missingFallback":noimg,"noSources":nosrc,"suggestion":"Every <picture> element must contain an <img> element as fallback for browsers that do not support picture"}))}else if nosrc>0{warn("images-picture-element",issues.join("; "),json!({"totalPictures":pics.len(),"noSources":nosrc,"suggestion":"Add <source> elements inside <picture> to provide alternative image formats"}))}else{let modern=pics.iter().filter(|p|select(**p,"source").iter().any(|e|e.value().attr("type").is_some_and(|s|s.contains("webp")||s.contains("avif")))).count();let sources:usize=pics.iter().map(|p|select(*p,"source").len()).sum();pass("images-picture-element",format!("All {} picture element(s) are valid ({modern} use modern formats)",pics.len()),json!({"totalPictures":pics.len(),"withModernFormats":modern,"avgSourcesPerPicture":format!("{:.1}",sources as f64/pics.len()as f64)}))});
    let mut found = vec![];
    let bg = compiled_regex(r#"(?i)background-image\s*:\s*url\s*\(\s*['"]?([^'")]+)['"]?\s*\)"#);
    for e in c.select("[style*=\"background-image\"]") {
        if let Some(cap) = bg.captures(e.value().attr("style").unwrap_or("")) {
            let url = cap[1].trim();
            if ["data:", "linear-gradient", "radial-gradient"]
                .iter()
                .any(|s| url.starts_with(s))
            {
                continue;
            }
            let tag = e.value().name();
            let important = ["header", "main", "article", "section", "hero", "banner"]
                .contains(&tag)
                || e.ancestors().filter_map(ElementRef::wrap).any(|p| {
                    ["header", "main", "article", "section"].contains(&p.value().name())
                        || [Some("banner"), Some("main")].contains(&p.value().attr("role"))
                });
            found.push(json!({"tag":tag,"url":if len(url)>80{format!("{}...",cut(url,77))}else{url.to_string()},"isImportant":important}));
        }
    }
    r.push(if found.is_empty(){pass("images-background-seo","No inline CSS background images detected",json!({"count":0}))}else{let d=json!({"totalCount":found.len(),"importantCount":found.iter().filter(|v|v["isImportant"]==true).count(),"examples":found.iter().take(10).collect::<Vec<_>>(),"recommendation":"Use <img> tags with descriptive alt text for important visual content instead of CSS background-image"});if found.len()<=1{pass("images-background-seo",format!("Found {} inline CSS background image (minimal usage)",found.len()),d)}else if found.len()>5{fail("images-background-seo",format!("Found {} inline CSS background images; significant visual content may be invisible to search engine crawlers",found.len()),d)}else{warn("images-background-seo",format!("Found {} inline CSS background images; these are not indexable by search engines",found.len()),d)}});
    r.push(oversized_delivery(c));
    r
}

fn security(c: &Context) -> Vec<Value> {
    let mut r = vec![];
    let url = c.url.as_str();
    let document_url = c.document_url();
    let https = document_url.scheme() == "https";
    let protocol = format!("{}:", document_url.scheme());
    let get = |k| c.header(k).unwrap_or("");
    r.push(if https {
        pass(
            "security-https",
            "Page is served over HTTPS",
            json!({"url":url,"protocol":protocol}),
        )
    } else {
        fail(
            "security-https",
            "Page is served over HTTP instead of HTTPS",
            json!({"url":url,"protocol":protocol}),
        )
    });
    let hsts = get("strict-transport-security");
    let parts = hsts
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty());
    let mut directives = HashMap::new();
    let mut duplicates = false;
    for part in parts {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        duplicates |= directives
            .insert(name.trim().to_ascii_lowercase(), value.trim())
            .is_some();
    }
    let age = (!duplicates)
        .then_some(())
        .and_then(|_| directives.get("max-age"))
        .and_then(|value| {
            let value = value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .unwrap_or(value);
            (!value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| value.parse::<i64>().ok())
                .flatten()
        });
    let sub = directives.contains_key("includesubdomains");
    let preload = directives.contains_key("preload");
    let hd = json!({"url":url,"headerValue":hsts,"maxAge":age,"includeSubDomains":sub,"preload":preload,"recommendedMaxAge":31536000});
    r.push(if !https {
        warn(
            "security-hsts",
            "HSTS only applies to HTTPS URLs; site is currently served over HTTP",
            json!({"url":url,"protocol":protocol}),
        )
    } else if hsts.is_empty() {
        fail(
            "security-hsts",
            "Strict-Transport-Security header is missing",
            json!({"url":url}),
        )
    } else if let Some(age) = age {
        if age == 0 {
            fail(
                "security-hsts",
                "HSTS max-age is zero, which disables the policy",
                hd,
            )
        } else if age < 31536000 {
            warn(
                "security-hsts",
                format!("HSTS max-age is {age} seconds (recommended: 31536000 seconds / 1 year)"),
                hd,
            )
        } else {
            let mut f = vec![format!("max-age={age}")];
            if sub {
                f.push("includeSubDomains".into())
            }
            if preload {
                f.push("preload".into())
            }
            pass(
                "security-hsts",
                format!("HSTS is properly configured: {}", f.join("; ")),
                hd,
            )
        }
    } else {
        fail(
            "security-hsts",
            "HSTS header is present but max-age directive is missing or invalid",
            hd,
        )
    });
    let csp = get("content-security-policy");
    let report = get("content-security-policy-report-only");
    let directives = |s: &str| -> Vec<String> {
        s.split([',', ';'])
            .filter_map(|p| p.split_whitespace().next().map(str::to_lowercase))
            .collect()
    };
    let dirs = directives(csp);
    let xfo = get("x-frame-options");
    let framing = ["deny", "sameorigin"].contains(&xfo.trim().to_lowercase().as_str());
    let missing: Vec<_> = [
        "default-src",
        "script-src",
        "style-src",
        "img-src",
        "frame-ancestors",
    ]
    .into_iter()
    .filter(|d| {
        !dirs.iter().any(|x| x == d)
            && !(["script-src", "style-src", "img-src"].contains(d)
                && dirs.iter().any(|x| x == "default-src"))
            && !(*d == "frame-ancestors" && framing)
    })
    .collect();
    r.push(if csp.is_empty()&&report.is_empty(){warn("security-csp","Content-Security-Policy header is missing. Consider adding CSP to prevent XSS attacks.",json!({"url":url}))}else if csp.is_empty(){warn("security-csp","Content-Security-Policy is in report-only mode. Consider enforcing the policy.",json!({"url":url,"mode":"report-only","headerValue":report,"directives":directives(report)}))}else{let d=json!({"url":url,"headerValue":csp,"directives":dirs,"missingRecommended":missing,"hasReportOnly":!report.is_empty()});if missing.is_empty(){pass("security-csp",format!("Content-Security-Policy is properly configured with {} directives",dirs.len()),d)}else{warn("security-csp",format!("Content-Security-Policy is present but missing recommended directives: {}",missing.join(", ")),d)}});
    let ancestors = dirs.iter().any(|name| name == "frame-ancestors");
    let mut d = json!({"url":url,"xFrameOptions":if xfo.is_empty(){Value::Null}else{json!(xfo)}});
    if c.header("content-security-policy").is_some() {
        d["hasFrameAncestors"] = json!(ancestors)
    }
    r.push(if xfo.is_empty()&&!ancestors{fail("security-x-frame-options","Neither X-Frame-Options nor CSP frame-ancestors is set. Site is vulnerable to clickjacking.",d)}else if xfo.is_empty(){pass("security-x-frame-options","CSP frame-ancestors directive is set (modern replacement for X-Frame-Options)",d)}else{d["value"]=json!(xfo);let norm=xfo.to_lowercase();if norm.trim().starts_with("allow-from"){warn("security-x-frame-options","X-Frame-Options ALLOW-FROM is deprecated and not supported in modern browsers. Use CSP frame-ancestors instead.",d)}else if !["deny","sameorigin"].contains(&norm.trim()){fail("security-x-frame-options",format!("X-Frame-Options has invalid value \"{xfo}\". Should be DENY or SAMEORIGIN."),d)}else{pass("security-x-frame-options",format!("X-Frame-Options is set to {}",xfo.to_uppercase()),d)}});
    let xct = get("x-content-type-options");
    r.push(if xct.is_empty(){fail("security-x-content-type-options","X-Content-Type-Options header is missing. Add \"nosniff\" to prevent MIME type sniffing attacks.",json!({"url":url}))}else if xct.trim().to_lowercase()!="nosniff"{fail("security-x-content-type-options",format!("X-Content-Type-Options has invalid value \"{xct}\". Should be \"nosniff\"."),json!({"url":url,"value":xct}))}else{pass("security-x-content-type-options","X-Content-Type-Options is correctly set to nosniff",json!({"url":url,"value":xct}))});
    let mut insecure = vec![];
    let mut blank = 0;
    for e in c.select("a[target='_blank' i]") {
        let href = e.value().attr("href").unwrap_or("").trim();
        if href.is_empty() || href.starts_with('#') {
            continue;
        }
        let Some(target) = c.resolve(href) else {
            continue;
        };
        if !matches!(target.scheme(), "http" | "https") {
            continue;
        }
        blank += 1;
        if target.host_str() == document_url.host_str() {
            continue;
        }
        let rel = e.value().attr("rel").unwrap_or("").to_ascii_lowercase();
        if !rel
            .split_ascii_whitespace()
            .any(|s| s == "noopener" || s == "noreferrer")
        {
            let t = text(e);
            insecure.push(json!({"href":href,"text":if t.is_empty(){"[no text]".into()}else{cut(&t,50)},"rel":if rel.is_empty(){"[none]"}else{&rel},"missingNoopener":true,"missingNoreferrer":true}));
        }
    }
    r.push(if insecure.is_empty(){pass("security-external-links","All external target=\"_blank\" links have noopener/noreferrer",json!({"checkedLinks":blank}))}else{warn("security-external-links",format!("{} external link(s) with target=\"_blank\" missing noopener/noreferrer",insecure.len()),json!({"insecureLinks":insecure.iter().take(10).collect::<Vec<_>>(),"totalInsecure":insecure.len(),"totalBlankLinks":blank}))});
    let forms = c.select("form");
    let insecure: Vec<_> = forms
        .iter()
        .filter_map(|form| {
            let attrs = form.value();
            let action = attrs.attr("action").unwrap_or("");
            let target = document_url.join(action).ok()?;
            (target.scheme() == "http").then(|| {
                json!({
                    "action":action,
                    "method":attrs.attr("method").unwrap_or("get").trim().to_ascii_lowercase(),
                    "id":attrs.attr("id").unwrap_or(""),
                    "name":attrs.attr("name").unwrap_or("")
                })
            })
        })
        .collect();
    r.push(if forms.is_empty() {
        pass(
            "security-form-https",
            "No forms found on page",
            json!({"formCount":0}),
        )
    } else if insecure.is_empty() {
        pass(
            "security-form-https",
            format!("All {} form(s) use secure actions", forms.len()),
            json!({"formCount":forms.len(),"isHttpsPage":https}),
        )
    } else {
        emit(
            "security-form-https",
            if insecure.iter().any(|v| v["method"] == "post") {
                "fail"
            } else {
                "warn"
            },
            format!("{} form(s) submit to insecure HTTP URLs", insecure.len()),
            json!({"insecureForms":insecure,"totalForms":forms.len(),"isHttpsPage":https}),
        )
    });
    let mut mixed = vec![];
    if https {
        for (selector, attr, kind) in [
            ("script[src^=\"http://\" i]", "src", "script"),
            (
                "link[rel=\"stylesheet\"][href^=\"http://\" i]",
                "href",
                "stylesheet",
            ),
            ("img[src^=\"http://\" i]", "src", "image"),
            ("iframe[src^=\"http://\" i]", "src", "iframe"),
            (
                "audio[src^=\"http://\" i], audio source[src^=\"http://\" i]",
                "src",
                "audio",
            ),
            (
                "video[src^=\"http://\" i], video source[src^=\"http://\" i]",
                "src",
                "video",
            ),
            ("object[data^=\"http://\" i]", "data", "object"),
            ("embed[src^=\"http://\" i]", "src", "embed"),
        ] {
            for e in c.select(selector) {
                mixed.push(json!({"type":kind,"url":e.value().attr(attr).unwrap_or("")}));
            }
        }
    }
    r.push(if !https{pass("security-mixed-content","Page is not HTTPS, mixed content check not applicable",json!({"isHttps":false}))}else if mixed.is_empty(){pass("security-mixed-content","No mixed content detected",json!({"isHttps":true}))}else{let active=mixed.iter().any(|v|["script","stylesheet","iframe","object","embed"].contains(&v["type"].as_str().unwrap_or("")));let mut counts=HashMap::new();for v in &mixed{*counts.entry(v["type"].as_str().unwrap_or("")).or_insert(0)+=1;}emit("security-mixed-content",if active{"fail"}else{"warn"},format!("Found {} HTTP resource(s) on HTTPS page",mixed.len()),json!({"mixedContent":mixed.iter().take(20).collect::<Vec<_>>(),"totalMixed":mixed.len(),"byType":counts,"hasActiveMixed":active}))});
    let pp = get("permissions-policy");
    let fp = get("feature-policy");
    let features = |s: &str| {
        compiled_regex(r"(?i)(?:^|,)\s*([a-z][a-z0-9-]*)\s*=\s*(?:\*|\([^)]*\))")
            .captures_iter(s)
            .map(|c| c[1].to_lowercase())
            .collect::<Vec<_>>()
    };
    r.push(if pp.is_empty()&&fp.is_empty(){warn("security-permissions-policy","Permissions-Policy header is missing. Consider adding to control browser features.",json!({"url":url}))}else if pp.is_empty(){warn("security-permissions-policy","Using deprecated Feature-Policy header. Migrate to Permissions-Policy.",json!({"url":url,"headerName":"Feature-Policy","headerValue":fp,"features":features(fp)}))}else{
        let fs = features(pp);
        let details = json!({"url":url,"headerValue":pp,"features":fs});
        if fs.is_empty() {
            warn("security-permissions-policy", "Permissions-Policy contains no recognizable feature declaration", details)
        } else {
            pass("security-permissions-policy",format!("Permissions-Policy header is set with {} feature(s)",fs.len()),details)
        }
    });
    let valid = [
        "no-referrer",
        "no-referrer-when-downgrade",
        "origin",
        "origin-when-cross-origin",
        "same-origin",
        "strict-origin",
        "strict-origin-when-cross-origin",
        "unsafe-url",
    ];
    let mut policy = get("referrer-policy").to_string();
    let mut source = "header";
    if policy.is_empty() {
        policy = c
            .attr("meta[name=\"referrer\"]", "content")
            .unwrap_or_default();
        source = "meta";
    }
    if source == "header"
        && let Some(value) = policy
            .split(',')
            .map(str::trim)
            .rev()
            .find(|value| valid.iter().any(|token| value.eq_ignore_ascii_case(token)))
    {
        policy = value.to_owned();
    }
    let norm = policy.to_lowercase();
    r.push(if policy.is_empty(){warn("security-referrer-policy","Referrer-Policy is not set. Consider adding to control referrer information.",json!({"url":url}))}else if !valid.contains(&norm.trim()){warn("security-referrer-policy",format!("Invalid Referrer-Policy value: \"{policy}\""),json!({"url":url,"policy":policy,"source":source,"validPolicies":valid}))}else if norm.trim()=="unsafe-url"{warn("security-referrer-policy","Referrer-Policy \"unsafe-url\" leaks full URL to all origins. Consider a stricter policy.",json!({"url":url,"policy":policy,"source":source,"recommendation":"strict-origin-when-cross-origin"}))}else{let recommended=["no-referrer","strict-origin","strict-origin-when-cross-origin","same-origin"].contains(&norm.trim());pass("security-referrer-policy",format!("Referrer-Policy is set to \"{policy}\"{}",if recommended{" (recommended)"}else{""}),json!({"url":url,"policy":policy,"source":source,"isRecommended":recommended}))});
    let passwords = c.count("input[type=\"password\"]");
    r.push(if https{pass("security-password-http","Page is served over HTTPS; password inputs are secure",json!({"isHttps":true,"passwordInputCount":passwords}))}else if passwords==0{pass("security-password-http","No password input fields found on this HTTP page",json!({"isHttps":false,"passwordInputCount":0}))}else{fail("security-password-http",format!("Found {passwords} password input(s) on an HTTP page; credentials will be transmitted in plaintext"),json!({"isHttps":false,"passwordInputCount":passwords,"recommendation":"Migrate the page to HTTPS to protect user credentials from interception"}))});
    let mut relative = vec![];
    for (selector, attr) in [
        ("link[href^=\"//\"]", "href"),
        ("script[src^=\"//\"]", "src"),
        ("img[src^=\"//\"]", "src"),
        ("source[src^=\"//\"]", "src"),
        ("source[srcset]", "srcset"),
        ("video[src^=\"//\"]", "src"),
        ("audio[src^=\"//\"]", "src"),
        ("iframe[src^=\"//\"]", "src"),
        ("embed[src^=\"//\"]", "src"),
        ("object[data^=\"//\"]", "data"),
    ] {
        for e in c.select(selector) {
            let v = e.value().attr(attr).unwrap_or("");
            let vals: Vec<&str> = if attr == "srcset" {
                v.split(',')
                    .filter_map(|s| s.split_whitespace().next())
                    .filter(|s| s.starts_with("//"))
                    .collect()
            } else {
                vec![v]
            };
            for v in vals {
                relative.push(json!({"tag":e.value().name(),"url":v,"attribute":attr}));
            }
        }
    }
    r.push(if relative.is_empty(){pass("security-protocol-relative","No protocol-relative URLs found in resource references",json!({"count":0}))}else{let mut tags=HashMap::new();for v in &relative{*tags.entry(v["tag"].as_str().unwrap_or("")).or_insert(0)+=1;}warn("security-protocol-relative",format!("Found {} protocol-relative URL(s) in resources; use explicit https:// instead",relative.len()),json!({"count":relative.len(),"byTag":tags,"examples":relative.iter().take(10).map(|v|format!("<{} {}=\"{}\">",v["tag"].as_str().unwrap_or(""),v["attribute"].as_str().unwrap_or(""),v["url"].as_str().unwrap_or(""))).collect::<Vec<_>>(),"recommendation":"Replace protocol-relative URLs (//example.com) with explicit https:// URLs to prevent potential HTTP downgrades"}))});
    let coop = c.header("cross-origin-opener-policy").map(str::trim);
    let cov = coop
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let d = json!({"url":url,"value":coop});
    r.push(if cov.is_empty(){warn("security-coop","Missing Cross-Origin-Opener-Policy header. Pages that open this one keep a reference to its window.",d)}else if cov=="unsafe-none"{warn("security-coop","Cross-Origin-Opener-Policy is \"unsafe-none\", which is the default and provides no isolation.",d)}else if !["same-origin","same-origin-allow-popups"].contains(&cov.as_str()){warn("security-coop",format!("Cross-Origin-Opener-Policy has unrecognised value \"{}\". Expected same-origin or same-origin-allow-popups.",coop.unwrap_or("")),d)}else{pass("security-coop",format!("Cross-Origin-Opener-Policy is \"{cov}\""),d)});
    let effective = if csp.is_empty() { report } else { csp };
    r.push(if effective.is_empty(){not_measured("security-csp-xss","No Content-Security-Policy to grade",json!({"url":url}),"not-applicable")}else{let mut ds=HashMap::new();for p in effective.split(';'){let mut ts=p.split_whitespace();if let Some(k)=ts.next(){ds.entry(k.to_lowercase()).or_insert_with(||ts.map(str::to_string).collect::<Vec<_>>());}}let scripts=ds.get("script-src").or_else(||ds.get("default-src")).cloned().unwrap_or_default();let lower:Vec<_>=scripts.iter().map(|s|s.to_lowercase()).collect();let nonce=lower.iter().any(|s|["'nonce-","'sha256-","'sha384-","'sha512-"].iter().any(|p|s.starts_with(p)));let has=|s:&str|lower.iter().any(|p|p==s);let mut crit=vec![];let mut adv=vec![];if has("'unsafe-inline'")&&!nonce&&!has("'strict-dynamic'"){crit.push("script-src allows 'unsafe-inline' with no nonce or hash")}
if has("*")||has("http:")||has("https:"){crit.push("script-src allows any host")}
if lower.is_empty(){crit.push("no script-src or default-src directive")}
if has("'unsafe-eval'"){adv.push("script-src allows 'unsafe-eval'")}
if !ds.contains_key("object-src")&&!ds.contains_key("default-src"){adv.push("no object-src directive (plugins can execute; set object-src 'none')")}
if !ds.contains_key("base-uri"){adv.push("no base-uri directive (a <base> injection can redirect relative scripts)")}let d=json!({"url":url,"reportOnly":csp.is_empty(),"scriptSrc":scripts,"critical":crit,"advisory":adv});if !crit.is_empty(){fail("security-csp-xss",format!("Content-Security-Policy does not effectively restrict scripts: {}",crit.join("; ")),d)}else if csp.is_empty(){warn("security-csp-xss","Restrictive Content-Security-Policy is report-only and does not enforce script restrictions",d)}else if !adv.is_empty(){warn("security-csp-xss",format!("Content-Security-Policy restricts scripts but could be tightened: {}",adv.join("; ")),d)}else{pass("security-csp-xss","Content-Security-Policy meaningfully restricts script execution",d)}});
    let mut disclosed = vec![];
    for k in [
        "x-powered-by",
        "x-aspnet-version",
        "x-aspnetmvc-version",
        "x-generator",
        "x-drupal-cache",
    ] {
        if !get(k).is_empty() {
            disclosed.push(json!({"header":k,"value":get(k)}));
        }
    }
    if re(r"\d+\.\d+", get("server")) {
        disclosed.push(json!({"header":"server","value":get("server")}));
    }
    let summary = disclosed
        .iter()
        .map(|v| {
            format!(
                "{}: {}",
                v["header"].as_str().unwrap_or(""),
                v["value"].as_str().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    r.push(if disclosed.is_empty(){pass("security-info-disclosure","Response headers do not disclose software versions",json!({"url":url,"disclosed":disclosed}))}else{warn("security-info-disclosure",format!("Response headers disclose the software stack ({summary}). Suppress or genericise these headers."),json!({"url":url,"disclosed":disclosed}))});
    let mut blocked = vec![];
    for e in c.select("input[onpaste], textarea[onpaste]") {
        let handler = e.value().attr("onpaste").unwrap_or("");
        if has_inline_code_marker(
            handler,
            r"\breturn[\t ]+false\s*(?:[;}]|$)|\bevent\s*\.\s*preventDefault\s*\(\s*\)",
        ) {
            let mut d = json!({"tag":e.value().name(),"handler":cut(handler,120)});
            for k in ["type", "name"] {
                if let Some(v) = e.value().attr(k).filter(|s| !s.is_empty()) {
                    d[k] = json!(v)
                }
            }
            blocked.push(d);
        }
    }
    let passwords = blocked.iter().filter(|v| v["type"] == "password").count();
    r.push(if blocked.is_empty(){pass("security-paste-blocking","No inputs block pasting",json!({"url":url,"blocked":blocked}))}else{fail("security-paste-blocking",format!("{} input(s) block pasting{}. This breaks password managers and encourages weaker passwords.",blocked.len(),if passwords>0{format!(", including {passwords} password field(s)")}else{String::new()}),json!({"url":url,"blocked":blocked}))});
    r.push(if effective.is_empty() {
        not_measured("security-trusted-types", "No Content-Security-Policy, so Trusted Types cannot be enforced yet", json!({"url":url}), "not-applicable")
    } else {
        let mut requirement = false;
        let mut policy_names = false;
        for policy in effective.split(',') {
            let mut policy_requirement = None;
            for directive in policy.split(';') {
                let mut tokens = directive.split_ascii_whitespace();
                match tokens.next().map(str::to_ascii_lowercase).as_deref() {
                    Some("require-trusted-types-for") => {
                        policy_requirement.get_or_insert_with(|| tokens.any(|token| token == "'script'"));
                    }
                    Some("trusted-types") => policy_names = true,
                    _ => {}
                }
            }
            requirement |= policy_requirement.unwrap_or(false);
        }
        let requires = !csp.is_empty() && requirement;
        let details = json!({"url":url,"requiresTrustedTypes":requires,"hasTrustedTypesDirective":policy_names});
        if requires {
            pass("security-trusted-types", "Content-Security-Policy requires Trusted Types for script sinks", details)
        } else {
            warn(
                "security-trusted-types",
                if csp.is_empty() {
                    "Report-only Content-Security-Policy does not enforce Trusted Types"
                } else {
                    "Content-Security-Policy does not set require-trusted-types-for 'script', which would block DOM-based XSS sinks."
                },
                details,
            )
        }
    });
    let mut assets = vec![];
    for (sel, attr, kind) in [
        ("script[src]", "src", "script"),
        ("link[rel=\"stylesheet\"][href]", "href", "stylesheet"),
    ] {
        for e in c.select(sel) {
            let raw = e.value().attr(attr).unwrap_or("");
            if raw.is_empty()
                || e.value()
                    .attr("integrity")
                    .is_some_and(|s| !s.trim().is_empty())
                || re(r"(?i)^(data|javascript|blob):", raw.trim())
            {
                continue;
            }
            if let Some(u) = c.resolve(raw)
                && ["http", "https"].contains(&u.scheme())
                && u.origin() != c.url.origin()
                && assets.len() < 8
            {
                assets.push(json!({"url":u.as_str(),"kind":kind}));
            }
        }
    }
    r.push(if assets.is_empty(){pass("security-sri","No cross-origin script or stylesheet is missing an integrity hash",json!({"assets":[]}))}else{warn("security-sri",format!("{} cross-origin asset(s) have no integrity hash",assets.len()),json!({"assets":assets,"recommendation":"Add an integrity attribute with a sha384 or sha256 hash, and crossorigin=\"anonymous\", to cross-origin scripts and stylesheets."}))});
    let mut hits = vec![];
    for e in c
        .select("script:not([src])")
        .into_iter()
        .filter(|&e| is_javascript(e))
    {
        let code = e.text().collect::<String>();
        let length = len(&code);
        if length < 1500
            || !has_inline_code_marker(
                &code,
                r"\b(?:eval|Function|atob|unescape|fromCharCode)\s*\(",
            )
        {
            continue;
        }
        let mut freq = HashMap::new();
        for ch in code.chars() {
            *freq.entry(ch).or_insert(0usize) += 1;
        }
        let characters = freq.values().sum::<usize>() as f64;
        let entropy: f64 = freq
            .values()
            .map(|n| {
                let p = *n as f64 / characters;
                -p * p.log2()
            })
            .sum();
        if entropy >= 4.8 && hits.len() < 3 {
            hits.push(json!({"length":length,"entropy":(entropy*100.).round()/100.}));
        }
    }
    r.push(if hits.is_empty(){pass("security-obfuscated-script","No obfuscated inline script found",json!({"hits":[]}))}else{warn("security-obfuscated-script",format!("{} inline script(s) are long, high-entropy, and call an eval-style function",hits.len()),json!({"hits":hits,"recommendation":"Remove the inline script if it is not yours. A legitimate decoder should live in a reviewed file, not an opaque block in the page."}))});
    let mut found = vec![];
    for e in c.select("a[href], form[action]") {
        let t = text(e).split_whitespace().collect::<Vec<_>>().join(" ");
        let brand = if re(
            "(?i)sign in with google|continue with google|log in with google",
            &t,
        ) {
            vec!["google.com", "accounts.google.com"]
        } else if re(
            "(?i)sign in with microsoft|continue with microsoft|log in with microsoft",
            &t,
        ) {
            vec!["microsoft.com", "login.microsoftonline.com", "live.com"]
        } else if re(
            "(?i)sign in with apple|continue with apple|log in with apple",
            &t,
        ) {
            vec!["apple.com", "appleid.apple.com"]
        } else {
            continue;
        };
        let href = e
            .value()
            .attr("href")
            .or_else(|| e.value().attr("action"))
            .unwrap_or("");
        if let Some(u) = c.resolve(href)
            && let Some(host) = u.host_str()
            && u.origin() != document_url.origin()
            && !brand
                .iter()
                .any(|h| host == *h || host.ends_with(&format!(".{h}")))
            && found.len() < 5
        {
            let mut observation = json!({"text":cut(&t,80),"host":host});
            if u.host_str() == document_url.host_str() {
                observation["destinationOrigin"] = json!(u.origin().ascii_serialization());
            }
            found.push(observation);
        }
    }
    r.push(if found.is_empty(){pass("security-brand-impersonation","Brand sign-in links point at the brand or this host",json!({"found":[]}))}else{let destination=if found.iter().any(|row| row.get("destinationOrigin").is_some()){"origin"}else{"host"};warn("security-brand-impersonation",format!("{} brand sign-in control(s) point at an unexpected {destination}",found.len()),json!({"found":found,"recommendation":"Point \"Sign in with …\" controls at the brand host, or at a URL on your own host that starts the real flow."}))});
    r.extend(security_tls(c));
    r.extend(security_cookies(c));
    r.push(secrets(c));
    r
}

fn security_tls(c: &Context) -> Vec<Value> {
    let mut r = vec![];
    let https = c.document_url().scheme() == "https";
    let observed = (https
        && (c.rule_enabled("security-ssl-expiry") || c.rule_enabled("security-ssl-protocol")))
    .then(|| c.tls_peer())
    .flatten();
    for (id, observation) in [
        (
            "security-ssl-expiry",
            "TLS peer certificate validity was not collected",
        ),
        (
            "security-ssl-protocol",
            "The negotiated TLS protocol was not collected",
        ),
    ] {
        if let Some(peer) = &observed {
            if id == "security-ssl-protocol" {
                let evidence = json!({"isHttps": true, "tlsVersion": peer.version, "source": "verified-tls-handshake"});
                r.push(if peer.version == "TLS 1.3" {
                    pass(id, "Verified TLS 1.3 in the audit handshake", evidence)
                } else {
                    warn(id, "The verified audit handshake negotiated TLS 1.2. Offer TLS 1.3 where clients support it.", evidence)
                });
                continue;
            }
            if let Some(expiry) = peer.not_after {
                let now = c
                    .now
                    .unwrap_or_else(|| jiff::Timestamp::now().as_millisecond());
                let remaining = expiry.saturating_sub(now);
                const DAY_MS: i64 = 86_400_000;
                let evidence = json!({"isHttps": true, "expiresAtMs": expiry, "remainingMs": remaining, "warningDays": 30, "source": "verified-tls-handshake"});
                r.push(if remaining <= 0 {
                    fail(id, "The observed TLS leaf certificate has reached its expiry time", evidence)
                } else if remaining <= 30 * DAY_MS {
                    warn(id, "The observed TLS leaf certificate expires within 30 days. Renew it before expiry.", evidence)
                } else {
                    pass(id, "The observed TLS leaf certificate expires in more than 30 days", evidence)
                });
                continue;
            }
        }
        r.push(not_measured(
            id,
            if https {
                observation
            } else {
                "No TLS session for an HTTP page"
            },
            json!({"isHttps":https}),
            if https {
                "could-not-verify"
            } else {
                "not-applicable"
            },
        ));
    }
    let mut http = c.url.clone();
    let _ = http.set_scheme("http");
    http.set_fragment(None);
    let expected = http.as_str().replacen("http:", "https:", 1);
    let page = c
        .rule_enabled("security-https-redirect")
        .then(|| c.fetch_raw_head(http.as_str()).ok())
        .flatten();
    let code = page.as_ref().map(|p| p.status).unwrap_or(0);
    let loc = page
        .as_ref()
        .and_then(|p| p.headers.get("location").cloned());
    let d = json!({"httpUrl":http.as_str(),"expectedHttpsUrl":expected,"statusCode":code,"redirectLocation":loc});
    r.push(if matches!(code, 0 | 429 | 503) {
        not_measured(
            "security-https-redirect",
            "Could not verify the HTTP redirect from the available response",
            d,
            "could-not-verify",
        )
    } else if (300..400).contains(&code) {
        if let Some(loc) = loc {
            if let Ok(u) = http.join(&loc) {
                if u.scheme() == "https" {
                    pass(
                        "security-https-redirect",
                        format!("HTTP redirects to HTTPS ({code} -> {loc})"),
                        d,
                    )
                } else {
                    fail(
                        "security-https-redirect",
                        format!(
                            "HTTP redirects to another HTTP URL instead of HTTPS ({code} -> {loc})"
                        ),
                        d,
                    )
                }
            } else {
                warn(
                    "security-https-redirect",
                    format!("HTTP redirects but location header is invalid: {loc}"),
                    d,
                )
            }
        } else {
            warn(
                "security-https-redirect",
                format!("HTTP returns redirect status {code} but no Location header"),
                d,
            )
        }
    } else if code == 200 {
        fail(
            "security-https-redirect",
            "HTTP version is accessible without redirecting to HTTPS",
            d,
        )
    } else {
        warn(
            "security-https-redirect",
            format!("HTTP version returns status {code} (expected 301/302 redirect to HTTPS)"),
            d,
        )
    });
    r
}
// RFC 6265 §5.1.1 uses unordered date tokens and UTC, not an email date.
// Civil arithmetic also covers 31 Dec 9999, beyond Jiff's Timestamp range.
fn cookie_expiry_ms(raw: &str) -> Option<i64> {
    use jiff::civil::{DateTime, date};

    fn digits(token: &str) -> &str {
        &token[..token.bytes().take_while(u8::is_ascii_digit).count()]
    }

    fn clock(token: &str) -> Option<(i8, i8, i8)> {
        let (h, rest) = token.split_once(':')?;
        let (m, rest) = rest.split_once(':')?;
        let s = digits(rest);
        if [h, m, s].iter().any(|field| field.len() > 2) {
            return None;
        }
        Some((h.parse().ok()?, m.parse().ok()?, s.parse().ok()?))
    }

    let (mut time, mut day, mut month, mut year) = (None, None, None, None);
    for token in raw.split(|c| matches!(c, '\t' | ' '..='/' | ';'..='@' | '['..='`' | '{'..='~')) {
        if time.is_none()
            && let Some(hms) = clock(token)
        {
            time = Some(hms);
            continue;
        }
        let number = digits(token);
        if day.is_none() && (1..=2).contains(&number.len()) {
            day = Some(number.parse().ok()?);
            continue;
        }
        if month.is_none()
            && let Some(index) = [
                "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
            ]
            .iter()
            .position(|name| token.get(..3).is_some_and(|s| s.eq_ignore_ascii_case(name)))
        {
            month = Some(index as i8 + 1);
            continue;
        }
        if year.is_none() && (2..=4).contains(&number.len()) {
            year = Some(number.parse::<i16>().ok()?);
        }
    }
    let year = match year? {
        y @ 0..=69 => 2000 + y,
        y @ 70..=99 => 1900 + y,
        100..=1600 => return None,
        y => y,
    };
    let (h, m, s) = time?;
    let expires = DateTime::new(year, month?, day?, h, m, s, 0).ok()?;
    let epoch = date(1970, 1, 1).at(0, 0, 0, 0);
    i64::try_from(expires.duration_since(epoch).as_millis()).ok()
}

fn security_cookies(c: &Context) -> Vec<Value> {
    let Some(cookies) = c.cookies.as_ref() else {
        return ["security-cookie-flags","security-cookie-lifetime"].into_iter().map(|id|not_measured(id,"Response cookies not available - Set-Cookie headers are only captured on a live fetch",Value::Null,"could-not-verify")).collect();
    };
    if cookies.is_empty() {
        return ["security-cookie-flags", "security-cookie-lifetime"]
            .into_iter()
            .map(|id| {
                pass(
                    id,
                    "No cookies set by the server on this response",
                    json!({"cookieCount":0}),
                )
            })
            .collect();
    }
    let names = |cs: &Vec<&Value>| {
        cs.iter()
            .map(|c| c["name"].as_str().unwrap_or("").to_string())
            .collect::<Vec<_>>()
    };
    let sessions: Vec<_> = cookies
        .iter()
        .filter(|c| {
            re(
                r"(?i)sess|^sid$|auth|token|login|csrf|xsrf|jwt|remember",
                c["name"].as_str().unwrap_or(""),
            )
        })
        .collect();
    let https = c.document_url().scheme() == "https";
    let missing_secure: Vec<_> = cookies
        .iter()
        .filter(|v| https && v["secure"] != true)
        .collect();
    let missing_http: Vec<_> = sessions
        .iter()
        .copied()
        .filter(|v| v["httpOnly"] != true)
        .collect();
    let missing_same: Vec<_> = cookies
        .iter()
        .filter(|v| v.get("sameSite").is_none())
        .collect();
    let invalid: Vec<_> = cookies
        .iter()
        .filter(|v| v["sameSite"] == "None" && v["secure"] != true)
        .collect();
    let mut d = json!({"cookieCount":cookies.len(),"sessionCookieCount":sessions.len(),"cookieNames":cookies.iter().map(|v|&v["name"]).collect::<Vec<_>>(),"missingSecure":names(&missing_secure),"missingHttpOnly":names(&missing_http),"missingSameSite":names(&missing_same),"invalidSameSiteNone":names(&invalid)});
    d["sessionCookieIdentification"] = json!("name-heuristic");
    if !missing_http.is_empty() {
        d["httpOnlyNote"] = json!(
            "Cookie names cannot establish authentication purpose. Check whether each cookie carries a session identifier or supports a client-readable token."
        );
    }
    let flags = if !invalid.is_empty() {
        fail(
            "security-cookie-flags",
            format!(
                "{} cookie(s) use SameSite=None without Secure and will be rejected by browsers: {}",
                invalid.len(),
                names(&invalid).join(", ")
            ),
            d,
        )
    } else if !missing_secure.is_empty() {
        warn(
            "security-cookie-flags",
            format!(
                "{} cookie(s) on an HTTPS page missing the Secure attribute: {}",
                missing_secure.len(),
                names(&missing_secure).join(", ")
            ),
            d,
        )
    } else if !missing_same.is_empty() {
        d["note"] = json!(
            "Browsers default these to Lax, but setting it explicitly documents the intent and avoids relying on a default that has changed before."
        );
        warn(
            "security-cookie-flags",
            format!(
                "{} cookie(s) have no SameSite attribute: {}",
                missing_same.len(),
                names(&missing_same).join(", ")
            ),
            d,
        )
    } else if !missing_http.is_empty() {
        not_measured(
            "security-cookie-flags",
            "Could not verify whether the cookies without HttpOnly carry authentication sessions",
            d,
            "could-not-verify",
        )
    } else {
        pass(
            "security-cookie-flags",
            format!(
                "All {} cookie(s) set appropriate security flags",
                cookies.len()
            ),
            d,
        )
    };
    let mut session_count = 0;
    let mut excessive = vec![];
    let mut invalid = vec![];
    let now = c
        .now
        .unwrap_or_else(|| jiff::Timestamp::now().as_millisecond());
    for v in cookies {
        let days = if let Some(seconds) = v["maxAge"].as_f64() {
            seconds / 86400.
        } else if let Some(raw) = v["expires"].as_str() {
            let Some(expiry) = cookie_expiry_ms(raw) else {
                invalid.push(&v["name"]);
                continue;
            };
            expiry.saturating_sub(now) as f64 / 86400000.
        } else {
            session_count += 1;
            continue;
        };
        if days > 400. {
            excessive.push(json!({"name":v["name"],"days":days.round()}));
        }
    }
    let mut d = json!({"cookieCount":cookies.len(),"sessionCookieCount":session_count,"excessiveLifetime":excessive,"capDays":400});
    if !invalid.is_empty() {
        d["invalidExpires"] = json!(invalid);
    }
    let lifetime = if excessive.is_empty() && !invalid.is_empty() {
        not_measured(
            "security-cookie-lifetime",
            "Could not verify cookie lifetime from Expires",
            d,
            "could-not-verify",
        )
    } else if excessive.is_empty() {
        pass(
            "security-cookie-lifetime",
            format!("All {} cookie(s) use a reasonable lifetime", cookies.len()),
            d,
        )
    } else {
        let worst = excessive
            .iter()
            .max_by(|a, b| a["days"].as_f64().partial_cmp(&b["days"].as_f64()).unwrap())
            .unwrap();
        d["note"] = json!(
            "Chrome trims stored lifetimes to 400 days, so the excess has no effect while still signalling long-term tracking intent to auditors."
        );
        warn(
            "security-cookie-lifetime",
            format!(
                "{} cookie(s) set a lifetime beyond the 400-day browser cap (longest: {} at {} days)",
                excessive.len(),
                worst["name"].as_str().unwrap_or(""),
                worst["days"].as_f64().unwrap_or(0.)
            ),
            d,
        )
    };
    vec![flags, lifetime]
}
fn secrets(c: &Context) -> Value {
    let patterns = [
        ("AWS Access Key", r"AKIA[0-9A-Z]{16}"),
        (
            "AWS Secret Key",
            r#"(?i)aws_secret_access_key\s*[:=]\s*["']?([A-Za-z0-9/+=]{40})["']?"#,
        ),
        ("Google API Key", r"AIza[0-9A-Za-z_-]{35}"),
        ("GitHub Token", r"gh[pousr]_[A-Za-z0-9_]{36,}"),
        ("Stripe Secret Key", r"sk_(?:live|test)_[0-9a-zA-Z]{24,}"),
        (
            "Stripe Restricted Key",
            r"rk_(?:live|test)_[0-9a-zA-Z]{24,}",
        ),
        (
            "Slack Token",
            r"xox[baprs]-[0-9]{10,13}-[0-9]{10,13}[a-zA-Z0-9-]*",
        ),
        (
            "Slack Webhook",
            r"hooks\.slack\.com/services/T[A-Z0-9]{8,}/B[A-Z0-9]{8,}/[a-zA-Z0-9]{20,}",
        ),
        ("Twilio API Key", r"SK[a-f0-9]{32}"),
        ("Twilio Account SID", r"AC[a-f0-9]{32}"),
        (
            "SendGrid API Key",
            r"SG\.[a-zA-Z0-9_-]{22}\.[a-zA-Z0-9_-]{43}",
        ),
        ("Mailgun API Key", r"key-[0-9a-zA-Z]{32}"),
        ("NPM Token", r"npm_[A-Za-z0-9]{36}"),
        ("RSA Private Key", r"-----BEGIN RSA PRIVATE KEY-----"),
        (
            "SSH Private Key",
            r"-----BEGIN (?:OPENSSH|EC|DSA|PGP) PRIVATE KEY-----",
        ),
        ("PEM Private Key", r"-----BEGIN PRIVATE KEY-----"),
        (
            "Basic Auth in URL",
            r#"(?i)https?://[a-zA-Z0-9_-]+:[^/@\s"'<>]+@[a-zA-Z0-9][-a-zA-Z0-9]*(?:\.[a-zA-Z0-9][-a-zA-Z0-9]*)+"#,
        ),
        (
            "Bearer Token (JWT)",
            r"(?i)bearer\s+eyJ[a-zA-Z0-9_-]+\.eyJ[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]+",
        ),
        (
            "MongoDB URI",
            r#"(?i)mongodb(?:\+srv)?://[a-zA-Z0-9_-]+:[^/@\s"'<>]+@(?:localhost|[a-zA-Z0-9][-a-zA-Z0-9]*(?:\.[a-zA-Z0-9][-a-zA-Z0-9]*)+)"#,
        ),
        (
            "PostgreSQL URI",
            r#"(?i)postgres(?:ql)?://[a-zA-Z0-9_-]+:[^/@\s"'<>]+@(?:localhost|[a-zA-Z0-9][-a-zA-Z0-9]*(?:\.[a-zA-Z0-9][-a-zA-Z0-9]*)+)"#,
        ),
        (
            "MySQL URI",
            r#"(?i)mysql://[a-zA-Z0-9_-]+:[^/@\s"'<>]+@(?:localhost|[a-zA-Z0-9][-a-zA-Z0-9]*(?:\.[a-zA-Z0-9][-a-zA-Z0-9]*)+)"#,
        ),
        ("Shopify Access Token", r"shpat_[a-fA-F0-9]{32}"),
        ("Shopify Shared Secret", r"shpss_[a-fA-F0-9]{32}"),
    ];
    let mut scan = c.html.clone();
    scan.push('\n');
    scan.push_str(
        &c.select("script:not([src])")
            .iter()
            .map(|e| e.text().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let mut found = vec![];
    let mut seen = HashSet::new();
    let mut bytype = HashMap::new();
    for (name, p) in patterns {
        let regex = compiled_regex(p);
        let mut count = 0;
        for m in regex.find_iter(&scan) {
            if !seen.insert(m.as_str().to_string()) {
                continue;
            }
            if count >= 5 {
                break;
            }
            count += 1;
            let v = m.as_str();
            let masked = if len(v) <= 12 {
                format!("{}****", cut(v, 4))
            } else {
                format!(
                    "{}...{}",
                    cut(v, 8),
                    v.chars()
                        .skip(v.chars().count().saturating_sub(4))
                        .collect::<String>()
                )
            };
            let context = "[redacted]";
            found.push(json!({"type":name,"match":masked,"context":context}));
            *bytype.entry(name).or_insert(0) += 1;
        }
    }
    if found.is_empty() {
        pass(
            "security-leaked-secrets",
            "No exposed secrets detected",
            json!({"patternsChecked":patterns.len()}),
        )
    } else {
        fail(
            "security-leaked-secrets",
            format!("Found {} potential exposed secret(s)", found.len()),
            json!({"secrets":found.iter().take(10).collect::<Vec<_>>(),"totalSecrets":found.len(),"byType":bytype}),
        )
    }
}

const GENERIC_ANCHORS: [&str; 15] = [
    "click here",
    "click",
    "here",
    "read more",
    "more",
    "learn more",
    "info",
    "link",
    "this",
    "page",
    "website",
    "site",
    "go",
    "continue",
    "details",
];
pub(crate) fn anchor_generic(s: &str, english: bool) -> bool {
    let t = s.trim();
    t.is_empty()
        || english
            && GENERIC_ANCHORS
                .iter()
                .any(|p| t.trim_end_matches('.').eq_ignore_ascii_case(p))
}
fn uniq(xs: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out = vec![];
    for x in xs {
        if !out.contains(&x) {
            out.push(x)
        }
    }
    out
}
fn normalized(s: &str) -> String {
    Url::parse(s)
        .map(|mut u| {
            u.set_fragment(None);
            u.to_string()
        })
        .unwrap_or_else(|_| s.to_string())
}
pub(crate) fn is_broken_internal_status(status: u16) -> bool {
    matches!(status, 404 | 410)
}

fn link_message(message: String, blocked: usize) -> String {
    if blocked > 0 {
        format!("{message}. robots.txt blocked {blocked} of them.")
    } else {
        message
    }
}

fn recorded_link(c: &Context, href: &str, allowed: &impl Fn(&Url) -> bool) -> Option<Value> {
    let record = c.lookup_peer(crate::peers::Identity::Exact, href)?;
    // A later HEAD can differ from the crawl's GET. Keep the denied GET chain.
    if record["redirectPolicyBlocked"] == true
        && let Some(destination) = record["blockedDestination"].as_str()
        && Url::parse(destination).is_ok_and(|url| !allowed(&url))
    {
        return Some(json!({"href":href,"classification":"robots-blocked",
            "blockedDestination":destination,"redirectChain":record["redirectChain"]}));
    }
    Some(record)
}

fn links(c: &Context, staging: bool) -> Vec<Value> {
    let mut r = vec![];
    let ls = &c.links;
    let total = ls.len();
    let internal: Vec<_> = ls.iter().filter(|l| l.is_internal).collect();
    let external: Vec<_> = ls.iter().filter(|l| !l.is_internal).collect();
    let targets = uniq(internal.iter().map(|l| normalized(&l.href)))
        .into_iter()
        .filter(|u| *u != normalized(c.url.as_str()))
        .collect::<Vec<_>>();
    let mut broken = vec![];
    let mut unchecked = vec![];
    let mut observations = Vec::new();
    let start = c.document_url();
    let fetcher = &c.fetcher;
    let live = c.robots_txt.as_deref();
    let filters = &c.url_filter_options;
    let robots = std::sync::LazyLock::new(|| fetcher.link_robots(live));
    let allowed = |target: &Url| {
        robots
            .as_ref()
            .is_none_or(|r| r.allows_link(&start, target, filters))
    };
    let mut blocked = 0;
    for href in targets
        .iter()
        .filter(|_| c.rule_enabled("links-broken-internal"))
    {
        let cached = recorded_link(c, href, &allowed);
        if let Some(sample) = cached
            .as_ref()
            .filter(|r| r["classification"] == "robots-blocked")
        {
            blocked += 1;
            unchecked.push(href.clone());
            if observations.len() < 24 {
                observations.push(sample.clone());
            }
            continue;
        }
        let cached = cached.and_then(|record| {
            let status = u16::try_from(record["statusCode"].as_u64()?).ok()?;
            let final_url = record["redirectChain"]
                .as_array()
                .and_then(|hops| hops.last())
                .and_then(|hop| hop["url"].as_str())
                .unwrap_or(href)
                .to_owned();
            (status > 0).then(|| {
                (
                    status,
                    final_url,
                    record["redirectChain"].clone(),
                    None,
                    Some("GET"),
                )
            })
        });
        let observation = match cached {
            Some(data) => Ok(data),
            None => c
                .fetcher
                .status_observation(href, None, Some(&allowed))
                .map(|(page, head, method)| {
                    (
                        page.status,
                        page.url.to_string(),
                        json!(page.redirect_chain),
                        head,
                        method,
                    )
                }),
        };
        match observation {
            Ok((status, final_url, chain, head, method)) => {
                c.link_responses
                    .borrow_mut()
                    .insert(href.clone(), json!({"status":status,"redirectChain":chain}));
                if is_broken_internal_status(status) {
                    broken.push(json!({"href":href,"statusCode":status,"finalUrl":final_url}));
                } else if status == 0 || status >= 400 {
                    unchecked.push(href.clone());
                }
                if (status >= 400 || status == 0 || head.is_some()) && observations.len() < 24 {
                    observations.push(json!({"href":href,"statusCode":status,"finalUrl":final_url,"classification":crate::external::response_class(status),"headStatus":head,"method":method}));
                }
            }
            Err(ref error)
                if let Some(denied) =
                    error.downcast_ref::<crate::context::CrawlRedirectDenied>() =>
            {
                blocked += 1;
                unchecked.push(href.clone());
                let sample = json!({"href":href,"classification":"robots-blocked","blockedDestination":denied.destination,"redirectChain":denied.hops});
                if observations.len() < 24 {
                    observations.push(sample.clone());
                }
                c.link_responses.borrow_mut().insert(href.clone(), sample);
            }
            Err(error) => {
                unchecked.push(href.clone());
                if observations.len() < 24 {
                    observations.push(
                        json!({"href":href,"classification":"no-response","headStatus":crate::context::rejected_head(&error),"method":crate::context::rejected_head(&error).map(|_|"GET"),"failure":crate::external::failure(&error.to_string())}),
                    );
                }
            }
        }
    }
    let checked = targets.len() - unchecked.len();
    let mut d = json!({"totalChecked":checked,"totalLinks":internal.len()});
    if blocked > 0 {
        d["robotsBlockedCount"] = json!(blocked);
    }
    if !observations.is_empty() {
        d["destinationSamples"] = json!(observations);
        d["sourceUrl"] = json!(c.url);
    }
    if !unchecked.is_empty() {
        d["uncheckedCount"] = json!(unchecked.len());
        d["uncheckedLinks"] = json!(unchecked.iter().take(10).collect::<Vec<_>>());
    }
    let id = "links-broken-internal";
    r.push(if targets.is_empty() {
        not_measured(
            id,
            "There are no distinct internal page destinations to check",
            json!({"totalLinks":internal.len(),"totalChecked":0}),
            "not-applicable",
        )
    } else if !broken.is_empty() {
        d["brokenCount"] = json!(broken.len());
        d["brokenLinks"] = json!(broken.iter().take(10).collect::<Vec<_>>());
        fail(
            id,
            format!(
                "Found {} broken internal link(s) out of {checked} checked",
                broken.len()
            ),
            d,
        )
    } else if !unchecked.is_empty() {
        let message = format!(
            "Could not verify {} of {} internal link targets",
            unchecked.len(),
            targets.len()
        );
        not_measured(id, link_message(message, blocked), d, "could-not-verify")
    } else {
        pass(
            id,
            format!("All {checked} internal link target(s) are accessible"),
            d,
        )
    });
    if c.rule_enabled("links-external-valid") {
        r.push(crate::external::rule_result(c));
    }
    let unique_internal: Vec<_> = internal
        .iter()
        .filter(|l| normalized(&l.href) != normalized(c.url.as_str()))
        .collect();
    r.push(if unique_internal.is_empty(){warn("links-internal-present","No internal links found on this page",json!({"internalLinkCount":0,"selfLinks":internal.len(),"suggestion":"Add internal links to improve site navigation and help search engines crawl your site"}))}else{pass("links-internal-present",format!("Found {} internal link(s) on this page",unique_internal.len()),json!({"internalLinkCount":unique_internal.len(),"examples":unique_internal.iter().take(5).map(|l|&l.href).collect::<Vec<_>>()}))});
    let mut issues = vec![];
    for (l, link) in c.links_with_elements() {
        let t = l.text.to_lowercase();
        let issue = if !l.is_internal
            && !l.is_no_follow
            && !has_link_rel(link, "sponsored")
            && ["sponsor", "advertis", "partner", "paid"]
                .iter()
                .any(|s| t.contains(s))
        {
            Some("Potentially sponsored external link without nofollow")
        } else if l.is_internal
            && l.is_no_follow
            && ![
                "/comment",
                "/comments",
                "/forum",
                "/forums",
                "/discussion",
                "/user",
                "/users",
                "/profile",
                "/profiles",
                "/review",
                "/reviews",
            ]
            .iter()
            .any(|s| l.href.to_lowercase().contains(s))
        {
            Some("Internal link with nofollow (may block PageRank flow)")
        } else {
            None
        };
        if let Some(issue) = issue {
            issues.push(json!({"href":l.href,"text":l.text,"issue":issue}));
        }
    }
    r.push(if issues.is_empty(){pass("links-nofollow-appropriate","Nofollow attributes appear to be used appropriately",json!({"totalLinks":total,"externalNofollow":external.iter().filter(|l|l.is_no_follow).count(),"internalNofollow":internal.iter().filter(|l|l.is_no_follow).count()}))}else{warn("links-nofollow-appropriate",format!("Found {} link(s) with potentially inappropriate nofollow usage",issues.len()),json!({"issueCount":issues.len(),"issues":issues.iter().take(10).collect::<Vec<_>>(),"suggestion":"Review nofollow usage: use for sponsored/UGC external links, avoid on internal navigation links"}))});
    let english = crate::context::english_document(&c.document);
    let mut issues = vec![];
    for l in ls {
        if anchor_generic(&l.text, english) {
            let issue = if l.text.trim().is_empty() {
                "Empty anchor text"
            } else {
                "Non-descriptive anchor text"
            };
            issues.push(json!({"href":l.href,"text":l.text,"issue":issue}));
        }
    }
    let id = "links-anchor-text";
    let details = json!({"issueCount":issues.len(),"totalLinks":total,"issues":issues.iter().take(10).collect::<Vec<_>>()});
    r.push(if !issues.is_empty() {
        let mut details = details;
        details["suggestion"] = json!("Use descriptive anchor text that tells users and search engines what the linked page is about");
        warn(id, format!("Found {} empty or generic anchor(s)", issues.len()), details)
    } else if total == 0 {
        not_measured(id, "No anchors to evaluate", details, "not-applicable")
    } else if !english {
        not_measured(id, "No empty anchors found; generic wording could not be assessed for this document", details, "could-not-verify")
    } else {
        pass(id, "No empty anchors or supported generic labels found", details)
    });
    let outgoing = internal
        .iter()
        .filter(|l| {
            Url::parse(&l.href).is_ok_and(|u| {
                !(u.host_str() == c.url.host_str()
                    && u.path() == c.url.path()
                    && u.query() == c.url.query())
            })
        })
        .count();
    r.push(if outgoing==0{warn("links-dead-end-pages","Page is a dead-end with no outgoing internal links",json!({"internalLinkCount":0,"recommendation":"Add navigation links, related content links, or breadcrumbs"}))}else{pass("links-dead-end-pages",format!("Page has {outgoing} outgoing internal link(s)"),json!({"internalLinkCount":outgoing}))});
    let http: Vec<_> = ls.iter().filter(|l| l.href.starts_with("http:")).collect();
    r.push(if c.url.scheme()!="https"{pass("links-https-downgrade","Page is not served over HTTPS, check not applicable",json!({"pageProtocol":"http"}))}else if http.is_empty(){pass("links-https-downgrade","All links maintain HTTPS security",json!({"totalLinksChecked":total}))}else{let domains=uniq(http.iter().filter_map(|l|Url::parse(&l.href).ok().and_then(|u|u.host_str().map(str::to_string))));warn("links-https-downgrade",format!("Found {} link(s) from HTTPS page to HTTP URLs",http.len()),json!({"httpLinkCount":http.len(),"httpDomains":domains.iter().take(10).collect::<Vec<_>>(),"httpLinks":http.iter().take(10).map(|l|json!({"href":l.href,"text":l.text})).collect::<Vec<_>>()}))});
    let domains = uniq(external.iter().map(|l| {
        Url::parse(&l.href)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "unknown".into())
    }));
    let mut d = json!({"externalLinkCount":external.len(),"uniqueDomains":domains.len(),"topDomains":domains.iter().take(10).collect::<Vec<_>>()});
    let development = |u: &Url| {
        u.host_str().and_then(|host| {
            if host == "localhost" || host.ends_with(".localhost") {
                return Some("localhost".to_owned());
            }
            host.trim_end_matches('.')
                .rsplit_once('.')?
                .0
                .split('.')
                .find(|label| {
                    matches!(
                        *label,
                        "staging" | "stage" | "dev" | "development" | "preprod" | "qa"
                    )
                })
                .map(str::to_owned)
        })
    };
    if !staging
        && c.rule_enabled("links-external-count")
        && development(&c.document_url()).is_none()
    {
        let suspects:Vec<_>=ls.iter().filter_map(|link|{
            let url=crate::context::validate_url(&link.href).ok()?;
            let label=development(&url)?;
            Some(json!({"source":c.document_url(),"target":url,"hostLabel":label,"anchor":link.text,"confidence":"possible"}))
        }).take(10).collect();
        if !suspects.is_empty() {
            d["possibleStagingLinks"] = json!(suspects);
        }
    }
    let has_staging = d.get("possibleStagingLinks").is_some();
    let mut count = if external.len() > 100 {
        d["threshold"] = json!(100);
        d["recommendation"] =
            json!("Reduce external links to essential, high-quality resources only");
        warn(
            "links-external-count",
            format!(
                "Page has {} external links (exceeds 100 threshold)",
                external.len()
            ),
            d,
        )
    } else if has_staging {
        warn(
            "links-external-count",
            "Possible development or staging links. Verify the intended destination before publishing.",
            d,
        )
    } else {
        pass(
            "links-external-count",
            format!(
                "Page has {} external link(s) across {} domain(s)",
                external.len(),
                domains.len()
            ),
            d,
        )
    };
    if has_staging {
        count["advisory"] = json!(true);
    }
    r.push(count);
    let mut invalid = vec![];
    let mut special = vec![];
    let phone_separators = compiled_regex(r"[\s\-()+.]");
    for e in c.select("a[href]") {
        let href = e.value().attr("href").unwrap_or("");
        let t = text(e);
        let t = cut(
            if t.is_empty() {
                e.value().attr("title").unwrap_or("")
            } else {
                &t
            },
            200,
        );
        let lower = href.to_lowercase();
        let reason = if href.is_empty() || href == "#" {
            Some("empty")
        } else if lower.starts_with("javascript:") {
            Some("javascript")
        } else if !re("(?i)^(mailto:|tel:|data:)", href) && c.resolve(href).is_none() {
            Some("malformed")
        } else {
            None
        };
        if let Some(reason) = reason {
            invalid.push(json!({"href":href,"reason":reason,"text":t}));
        }
        if lower.starts_with("tel:") || lower.starts_with("mailto:") {
            let kind = if lower.starts_with("tel:") {
                "tel"
            } else {
                "mailto"
            };
            let v = href.split_once(':').map(|(_, v)| v).unwrap_or("");
            let v = if kind == "mailto" {
                v.split('?').next().unwrap_or("")
            } else {
                v
            };
            let issue = if kind == "tel" {
                let digits = phone_separators.replace_all(v, "");
                if v.is_empty() {
                    Some("Empty phone number")
                } else if !re(r"^\d{7,15}$", &digits) {
                    Some("Invalid phone format (should be 7-15 digits)")
                } else {
                    None
                }
            } else if v.is_empty() {
                Some("Empty email address")
            } else if !re(r"^[^\s@]+@[^\s@]+\.[^\s@]+$", v) {
                Some("Invalid email format")
            } else {
                None
            };
            let mut d =
                json!({"type":kind,"href":href,"value":v,"text":t,"isValid":issue.is_none()});
            if let Some(issue) = issue {
                d["issue"] = json!(issue)
            }
            special.push(d);
        }
    }
    let mut by = HashMap::new();
    for v in &invalid {
        *by.entry(v["reason"].as_str().unwrap_or("")).or_insert(0) += 1;
    }
    let summary = [
        ("empty", "empty href(s)"),
        ("javascript", "javascript: link(s)"),
        ("malformed", "malformed URL(s)"),
    ]
    .iter()
    .filter_map(|(k, label)| by.get(k).map(|n| format!("{n} {label}")))
    .collect::<Vec<_>>()
    .join(", ");
    r.push(if invalid.is_empty(){pass("links-invalid","No invalid links found",json!({"invalidCount":0}))}else{warn("links-invalid",format!("Found {} invalid link(s): {summary}",invalid.len()),json!({"invalidCount":invalid.len(),"byReason":by,"invalidLinks":invalid.iter().take(10).collect::<Vec<_>>(),"recommendation":"Replace javascript: links with buttons, fix malformed URLs, add proper hrefs to empty links"}))});
    let invalid: Vec<_> = special
        .iter()
        .filter(|v| v["isValid"] == false)
        .map(|v| {
            let mut v = v.clone();
            v.as_object_mut().unwrap().remove("isValid");
            v
        })
        .collect();
    let tel = invalid.iter().filter(|v| v["type"] == "tel").count();
    let mail = invalid.len() - tel;
    let mut issues = vec![];
    if tel > 0 {
        issues.push(format!("{tel} invalid phone number(s)"))
    }
    if mail > 0 {
        issues.push(format!("{mail} invalid email(s)"))
    }
    r.push(if special.is_empty(){pass("links-tel-mailto","No tel: or mailto: links found",json!({"totalSpecialLinks":0}))}else if invalid.is_empty(){pass("links-tel-mailto",format!("All {} tel:/mailto: link(s) have valid formats",special.len()),json!({"totalSpecialLinks":special.len(),"telCount":special.iter().filter(|v|v["type"]=="tel").count(),"mailtoCount":special.iter().filter(|v|v["type"]=="mailto").count()}))}else{warn("links-tel-mailto",format!("Found {} invalid special link(s): {}",invalid.len(),issues.join(", ")),json!({"totalSpecialLinks":special.len(),"invalidCount":invalid.len(),"invalidTelCount":tel,"invalidMailtoCount":mail,"invalidLinks":invalid.iter().take(10).collect::<Vec<_>>(),"recommendation":"Use E.164 format for phone numbers (+1234567890), use valid email format for mailto"}))});
    if c.rule_enabled("links-redirect-chains") {
        r.push(link_redirect_chains(c, &targets, &allowed));
    }
    let mut found = Vec::new();
    for element in c.select("a[href], link[href], script[src], img[src]") {
        let href = element
            .value()
            .attr("href")
            .or_else(|| element.value().attr("src"))
            .unwrap_or("");
        let url = if href.trim().starts_with("//") {
            c.document_url().join(href)
        } else {
            Url::parse(href)
        };
        let Ok(url) = url else { continue };
        if !matches!(url.scheme(), "http" | "https") {
            continue;
        }
        let local_host = match url.host() {
            Some(url::Host::Domain(host)) => {
                let host = host.trim_end_matches('.');
                host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost")
            }
            Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_unspecified(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback() || ip.is_unspecified(),
            None => false,
        };
        if local_host || matches!(url.port(), Some(3000 | 8080 | 8000 | 4200 | 5173 | 5000)) {
            let value = json!({"element":element.value().name(),"href":href});
            if !found.contains(&value) {
                found.push(value);
            }
        }
    }
    r.push(if found.is_empty(){pass("links-localhost","No localhost or development URL references found",json!({"totalElementsChecked":total}))}else{fail("links-localhost",format!("Found {} localhost/development URL reference(s)",found.len()),json!({"localhostCount":found.len(),"localhostLinks":found.iter().take(10).collect::<Vec<_>>(),"recommendation":"Replace localhost and development URLs with production URLs before deploying"}))});
    let mut found = vec![];
    for element in c.select("[href], [src]") {
        let value = element
            .value()
            .attr("href")
            .or_else(|| element.value().attr("src"))
            .unwrap_or("");
        let href = value.trim();
        let reason = if href
            .get(..5)
            .is_some_and(|part| part.eq_ignore_ascii_case("file:"))
        {
            Some("file:// protocol")
        } else if matches!(href.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
        {
            Some("absolute OS path")
        } else {
            None
        };
        if let Some(reason) = reason {
            found.push(json!({"element":element.value().name(),"href":value,"reason":reason}));
        }
    }
    r.push(if found.is_empty(){pass("links-local-file","No local file references found",Value::Null)}else{fail("links-local-file",format!("Found {} local file reference(s)",found.len()),json!({"localFileCount":found.len(),"localFiles":found.iter().take(10).collect::<Vec<_>>(),"recommendation":"Replace local file references with proper relative or absolute HTTP/HTTPS URLs"}))});
    if c.rule_enabled("links-broken-fragment") {
        r.push(fragment_links(c));
    }
    r.push(if total>300{fail("links-excessive",format!("Page has {total} links, which exceeds the recommended maximum of 300"),json!({"totalLinks":total,"threshold":300,"recommendation":"Reduce the number of links to avoid diluting page authority and hurting crawl efficiency"}))}else if total>100{warn("links-excessive",format!("Page has {total} links, which is above the recommended 100"),json!({"totalLinks":total,"threshold":100,"recommendation":"Consider reducing links to improve page authority distribution"}))}else{pass("links-excessive",format!("Page has {total} link(s), within recommended limits"),json!({"totalLinks":total}))});
    let mut found = vec![];
    for sel in ["a[onclick]", "span[onclick], div[onclick], button[onclick]"] {
        for e in c.select(sel) {
            let onclick = e.value().attr("onclick").unwrap_or("");
            if e.value().name() == "a"
                && e.value().attr("href").is_some_and(|href| {
                    !href.trim().is_empty()
                        && href.trim() != "#"
                        && c.resolve(href)
                            .is_some_and(|url| matches!(url.scheme(), "http" | "https"))
                })
            {
                continue;
            }
            if [
                "window.location",
                "location.href",
                "location.assign",
                "location.replace",
                "document.location",
            ]
            .iter()
            .any(|p| onclick.to_lowercase().contains(p))
            {
                let t = text(e);
                found.push(json!({"element":e.value().name(),"onclick":cut(onclick,100),"text":if t.is_empty(){"[no text]".into()}else{cut(&t,80)}}));
            }
        }
    }
    r.push(if found.is_empty(){pass("links-onclick","No onclick-based navigation detected",Value::Null)}else{fail("links-onclick",format!("Found {} element(s) using onclick for navigation",found.len()),json!({"onclickNavCount":found.len(),"elements":found.iter().take(10).collect::<Vec<_>>(),"recommendation":"Use proper <a href=\"...\"> links for navigation so search engines can discover and index linked pages"}))});
    let mut white = vec![];
    let mut untrimmed = vec![];
    for e in c.select("a[href]") {
        let href = e.value().attr("href").unwrap_or("");
        let t = text(e);
        let t = if t.is_empty() {
            "[no text]".into()
        } else {
            cut(&t, 80)
        };
        if !href.is_empty() && href.trim().is_empty() {
            white.push(t);
        } else if !href.is_empty() && href.trim() != href {
            untrimmed.push(json!({"href":cut(href,100),"text":t}));
        }
    }
    let count = white.len() + untrimmed.len();
    r.push(if count==0{pass("links-whitespace-href","All link hrefs are free of whitespace issues",Value::Null)}else{warn("links-whitespace-href",format!("Found {count} link(s) with whitespace issues in href attributes"),json!({"totalIssues":count,"whitespaceOnlyCount":white.len(),"untrimmedCount":untrimmed.len(),"whitespaceOnlyLinks":white.iter().take(5).collect::<Vec<_>>(),"untrimmedLinks":untrimmed.iter().take(5).collect::<Vec<_>>(),"recommendation":"Trim whitespace from href attributes and replace whitespace-only hrefs with valid URLs"}))});
    let mut found = vec![];
    let scheme = compiled_regex(r"(?i)^([a-z][a-z0-9+.-]*):");
    for e in c.select("a[href]") {
        let href = e.value().attr("href").unwrap_or("");
        if let Some(cap) = scheme.captures(href.trim()) {
            let protocol = cap[1].to_lowercase();
            if !["http", "https", "tel", "mailto", "javascript"].contains(&protocol.as_str()) {
                let t = text(e);
                found.push(json!({"href":href,"protocol":protocol,"text":cut(if t.is_empty(){e.value().attr("title").unwrap_or("")}else{&t},200)}));
            }
        }
    }
    let protocols = uniq(
        found
            .iter()
            .map(|v| v["protocol"].as_str().unwrap_or("").into()),
    );
    r.push(if found.is_empty(){pass("links-non-http-protocol","All links use HTTP(S), tel: or mailto: protocols",json!({"totalLinksChecked":c.count("a[href]")}))}else{warn("links-non-http-protocol",format!("Found {} link(s) using non-HTTP protocol(s): {}",found.len(),protocols.join(", ")),json!({"nonHttpLinkCount":found.len(),"protocols":protocols,"nonHttpLinks":found.iter().take(10).collect::<Vec<_>>(),"recommendation":"Review links using non-HTTP protocols; browsers hand them to external handlers, so prefer HTTP(S) URLs unless the protocol is intentional"}))});
    let mut found = vec![];
    for e in c.select("a[href]") {
        let href = e.value().attr("href").unwrap_or("");
        let rel = e.value().attr("rel").unwrap_or("").to_lowercase();
        if !rel.split_whitespace().any(|s| s == "nofollow")
            || href.trim().is_empty()
            || href.trim().starts_with(['#', '?'])
            || re(r"(?i)^(mailto|tel|javascript|data):", href.trim())
        {
            continue;
        }
        if let Some(u) = c.resolve(href.trim())
            && ["http", "https"].contains(&u.scheme())
            && u.host_str() == c.url.host_str()
            && found.len() < 8
        {
            found.push(json!({"href":href,"text":cut(&text(e).split_whitespace().collect::<Vec<_>>().join(" "),80)}));
        }
    }
    r.push(if found.is_empty(){pass("links-nofollow-internal","No internal links carry rel=nofollow",json!({"links":[]}))}else{warn("links-nofollow-internal",format!("{} internal link(s) carry rel=nofollow",found.len()),json!({"links":found,"recommendation":"Remove nofollow from links to your own pages. Keep it for untrusted, sponsored, or user-generated external links."}))});
    r.extend(inbound(c));
    r
}

pub(crate) fn fragment_parts(raw: &str) -> (&str, Option<String>) {
    // Text fragment directives are consumed by the browser before ID lookup.
    let raw = raw.split_once(":~:").map_or(raw, |(anchor, _)| anchor);
    (raw, crate::rules::group1::percent_decode(raw))
}

fn fragment_links(c: &Context) -> Value {
    const RULE: &str = "links-broken-fragment";
    let document = c.document_url();
    let rendered = c.peers.is_none().then(|| c.fragment_render()).flatten();
    let local = std::cell::LazyCell::new(|| {
        crate::peers::fragment_targets(rendered.as_ref().unwrap_or(&c.document))
            .collect::<HashSet<_>>()
    });
    let mut checked = 0;
    let mut unchecked = 0;
    let mut unavailable = Vec::new();
    let mut missing = HashSet::new();
    let mut broken = Vec::new();
    for (url, link) in c.raw_discovery_elements() {
        let Some(raw) = url.fragment() else {
            continue;
        };
        let (raw, decoded) = fragment_parts(raw);
        if raw.is_empty()
            || !url.username().is_empty()
            || url.password().is_some()
            || !document.username().is_empty()
            || document.password().is_some()
        {
            continue;
        }
        let fragment = decoded.as_deref().unwrap_or(raw);
        let result = if let Some(peers) = &c.peers {
            peers
                .capture(peers.fragment_target(&c.normalize_site_url(url.as_str()), raw, fragment))
                .flatten()
        } else if normalized(url.as_str()) == normalized(document.as_str()) {
            Some((
                document.to_string(),
                local.contains(raw) || local.contains(fragment),
                None,
            ))
        } else {
            None
        };
        let evidence = || json!({"sourceUrl":document,"originalHref":link.attr("href"),"href":url,"fragment":raw});
        let Some((destination, found, redirected)) = result else {
            unchecked += 1;
            if unavailable.len() < 5 {
                unavailable.push(evidence());
            }
            continue;
        };
        let fragment = redirected.as_deref().unwrap_or(fragment);
        if fragment.is_empty() {
            continue;
        }
        checked += 1;
        if !found
            && !fragment.eq_ignore_ascii_case("top")
            && missing.insert(url.as_str().to_owned())
            && broken.len() < 5
        {
            let mut item = evidence();
            item["destination"] = json!(destination);
            item["fragment"] = json!(redirected.as_deref().unwrap_or(raw));
            broken.push(item);
        }
    }
    let mut details = json!({"fragmentLinksChecked":checked});
    if unchecked > 0 {
        details["uncheckedCount"] = json!(unchecked);
        details["uncheckedLinks"] = json!(unavailable);
    }
    if !broken.is_empty() {
        details["brokenCount"] = json!(missing.len());
        details["brokenFragments"] = json!(
            broken
                .iter()
                .map(|link| &link["fragment"])
                .collect::<Vec<_>>()
        );
        details["brokenLinks"] = json!(broken);
        details["totalFragmentLinks"] = json!(checked + unchecked);
        details["recommendation"] =
            json!("Update each link or add the missing ID to the destination page.");
        warn(
            RULE,
            format!("Links to missing page sections: {}", missing.len()),
            details,
        )
    } else if unchecked > 0 {
        not_measured(
            RULE,
            format!(
                "Unverified section links: {unchecked}. Include the destination HTML pages in the crawl."
            ),
            details,
            "could-not-verify",
        )
    } else if checked == 0 {
        pass(RULE, "No links to page sections found", details)
    } else {
        pass(
            RULE,
            format!("All links to page sections have matching targets ({checked} checked)"),
            details,
        )
    }
}

fn link_redirect_chains(c: &Context, targets: &[String], allowed: &impl Fn(&Url) -> bool) -> Value {
    let id = "links-redirect-chains";
    if targets.is_empty() {
        return pass(id, "No internal links to check", json!({"totalChecked":0}));
    }
    let mut redirects = vec![];
    let mut unchecked_redirects = vec![];
    let mut blocked = vec![];
    'target: for u in targets.iter().take(20) {
        let recorded = c
            .link_responses
            .borrow()
            .get(u)
            .cloned()
            .or_else(|| recorded_link(c, u, allowed));
        if let Some(sample) = recorded
            .as_ref()
            .filter(|r| r["classification"] == "robots-blocked")
        {
            unchecked_redirects.push(u);
            blocked.push(sample.clone());
            continue;
        }
        if let Some(record) = recorded.filter(|r| {
            r["status"]
                .as_u64()
                .or_else(|| r["statusCode"].as_u64())
                .is_some_and(|s| s > 0)
        }) {
            let hops = record["redirectChain"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if hops.len() > 1 {
                let chain: Vec<_> = hops.iter().map(|h| &h["url"]).collect();
                let mut details =
                    json!({"url":u,"redirectCount":hops.len()-1,"chain":chain,"hops":hops});
                if let Some(last) = hops.last()
                    && last["statusCode"]
                        .as_u64()
                        .or_else(|| last["status"].as_u64())
                        .is_some_and(|s| !(300..400).contains(&s))
                {
                    details["finalUrl"] = last["url"].clone();
                } else {
                    details["truncated"] = json!(true);
                }
                redirects.push(details);
            } else if matches!(
                record["status"]
                    .as_u64()
                    .or_else(|| record["statusCode"].as_u64()),
                Some(300..=399 | 429 | 503)
            ) {
                unchecked_redirects.push(u);
            }
            continue;
        }
        let mut current = u.clone();
        let mut chain = vec![u.clone()];
        let mut hops = Vec::new();
        let mut count = 0;
        let mut reached_destination = false;
        for _ in 0..5 {
            if Url::parse(&current).is_ok_and(|url| !allowed(&url)) {
                unchecked_redirects.push(u);
                let sample = json!({"href":u,"classification":"robots-blocked","blockedDestination":current,"redirectChain":hops});
                c.link_responses
                    .borrow_mut()
                    .insert(u.clone(), sample.clone());
                blocked.push(sample);
                continue 'target;
            }
            let p = match c.fetch_raw_head(&current) {
                Ok(response) if !matches!(response.status, 0 | 429 | 503) => response,
                Ok(_) | Err(_) => {
                    unchecked_redirects.push(u);
                    break;
                }
            };
            hops.push(json!({"url":current,"statusCode":p.status,"location":p.header("location")}));
            if !(300..400).contains(&p.status) {
                reached_destination = true;
                break;
            }
            let Some(location) = p.headers.get("location") else {
                break;
            };
            let Some(next) = Url::parse(&current)
                .ok()
                .and_then(|u| u.join(location).ok())
            else {
                break;
            };
            current = next.to_string();
            chain.push(current.clone());
            count += 1;
        }
        if !hops.is_empty() {
            c.link_responses
                .borrow_mut()
                .insert(u.clone(), json!({"redirectChain":hops}));
        }
        if count > 0 {
            let mut details = json!({"url":u,"redirectCount":count,"chain":chain,"hops":hops});
            if reached_destination {
                details["finalUrl"] = json!(current);
            } else {
                details["lastObservedLocation"] = json!(current);
                details["truncated"] = json!(true);
            }
            redirects.push(details);
        }
    }
    let long: Vec<_> = redirects
        .iter()
        .filter(|v| v["redirectCount"].as_u64().unwrap_or(0) >= 3)
        .collect();
    let short: Vec<_> = redirects
        .iter()
        .filter(|v| v["redirectCount"].as_u64().unwrap_or(0) < 3)
        .collect();
    let checked = targets.len().min(20) - unchecked_redirects.len();
    let mut details = json!({"totalChecked":checked,"totalInternalLinks":targets.len()});
    if !blocked.is_empty() {
        details["robotsBlockedCount"] = json!(blocked.len());
        details["robotsBlockedLinks"] = json!(blocked);
    }
    if !unchecked_redirects.is_empty() {
        details["uncheckedCount"] = json!(unchecked_redirects.len());
        details["uncheckedLinks"] = json!(unchecked_redirects.iter().take(10).collect::<Vec<_>>());
    }
    if redirects.is_empty() {
        return if unchecked_redirects.is_empty() {
            pass(
                id,
                format!("All {checked} sampled internal link(s) resolve directly"),
                details,
            )
        } else {
            not_measured(
                id,
                link_message(
                    format!(
                        "Could not verify {} sampled internal link(s)",
                        unchecked_redirects.len()
                    ),
                    blocked.len(),
                ),
                details,
                "could-not-verify",
            )
        };
    }
    details["recommendation"] = json!("Update links to point directly to final destination URLs");
    if long.is_empty() {
        details["redirectingLinkCount"] = json!(short.len());
        details["redirectingLinks"] = json!(short.iter().take(10).collect::<Vec<_>>());
        warn(
            id,
            format!("Found {} link(s) with 1-2 redirect hops", short.len()),
            details,
        )
    } else {
        details["longChainCount"] = json!(long.len());
        details["shortChainCount"] = json!(short.len());
        details["redirectingLinks"] = json!(short.iter().take(10).collect::<Vec<_>>());
        details["longChains"] = json!(long.iter().take(5).collect::<Vec<_>>());
        fail(
            id,
            format!("Found {} link(s) with 3+ redirect hops", long.len()),
            details,
        )
    }
}

pub(crate) struct InboundGraph {
    entry: String,
    sitemap_only: bool,
    pub(super) db: GraphStore,
}

impl InboundGraph {
    pub(crate) fn shared(c: &Context) -> Option<Arc<Self>> {
        if c.peer_count() == 0 {
            return None;
        }
        Some(
            c.crawl_links
                .as_ref()
                .filter(|cache| cache.matches(c))
                .map_or_else(|| Arc::new(Self::new(c)), |cache| cache.inbound(c)),
        )
    }

    pub(crate) fn check(&self) -> anyhow::Result<()> {
        self.db.check()
    }
    pub(crate) fn distance_for(&self, url: &str) -> Option<usize> {
        self.db.read(|db| {
            Ok(db
                .prepare_cached("SELECT depth FROM paths WHERE url=?1")?
                .query_row([url], |r| r.get(0))
                .optional()?)
        })
    }
    pub(crate) fn new(c: &Context) -> Self {
        let first = &c.peer_at(0).unwrap_or_default();
        let entry = first
            .get("linkedGraphEntry")
            .unwrap_or(&first["url"])
            .as_str()
            .map(|url| c.normalize_site_url(url))
            .unwrap_or_default();
        let db = GraphStore::build(|db| {
            db.execute_batch("CREATE TABLE audited(url TEXT PRIMARY KEY) WITHOUT ROWID;
              CREATE TABLE redirects(src TEXT PRIMARY KEY,dst TEXT) WITHOUT ROWID;
              CREATE TABLE adj(src TEXT,dst TEXT,PRIMARY KEY(src,dst)) WITHOUT ROWID;
              CREATE TABLE english(href TEXT, label TEXT, PRIMARY KEY(href,label)) WITHOUT ROWID;
              CREATE TABLE edges(dst TEXT, data TEXT);
              CREATE INDEX by_destination ON edges(dst);
              CREATE TABLE parents(dst TEXT,src TEXT,UNIQUE(dst,src));
              CREATE TABLE paths(url TEXT PRIMARY KEY,depth INTEGER,done INTEGER DEFAULT 0) WITHOUT ROWID;
              CREATE INDEX pending_depth ON paths(depth) WHERE done=0;")?;
            db.execute(
                "INSERT INTO audited VALUES(?1)",
                [c.normalize_site_url(c.url.as_str())],
            )?;
            for page in c.peer_rows() {
                let Some(url) = page["url"].as_str() else {
                    continue;
                };
                db.prepare_cached("INSERT OR IGNORE INTO audited VALUES(?1)")?
                    .execute([c.normalize_site_url(url)])?;
                if page["redirectPolicyBlocked"] == true || page["statusCode"] == 0 {
                    continue;
                }
                let (Ok(requested), Some(chain)) = (
                    crate::context::validate_url(url),
                    page["redirectChain"].as_array(),
                ) else {
                    continue;
                };
                let final_url = crate::context::final_response_url(&requested, chain);
                let from = c.normalize_site_url(requested.as_str());
                let to = c.normalize_site_url(final_url.as_str());
                if from != to && (requested.origin() == final_url.origin() || from == entry) {
                    db.prepare_cached("INSERT OR REPLACE INTO redirects VALUES(?1,?2)")?
                        .execute(params![from, to])?;
                }
            }
            let canonical_selector = Selector::parse("link[rel=canonical]").unwrap();
            for p in c.peer_rows() {
                let from = p["url"].as_str().unwrap_or("");
                let Ok(requested) = Url::parse(from) else {
                    continue;
                };
                let base = crate::context::final_response_url(
                    &requested,
                    p["redirectChain"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                );
                let from = c.normalize_site_url(from);
                let redirect = db
                    .prepare_cached("SELECT dst FROM redirects WHERE src=?1")?
                    .query_row([&from], |r| r.get::<_, String>(0))
                    .optional()?;
                let effective = redirect.as_ref().unwrap_or(&from);
                // A cross-origin redirect is outside the graph unless it defines the crawl entry.
                if base.origin() != requested.origin() && from != entry {
                    continue;
                }
                let doc = c.peer_html(&p).unwrap_or_default().into_document();
                let canonical = doc
                    .select(&canonical_selector)
                    .next()
                    .and_then(|e| e.value().attr("href"))
                    .and_then(|h| base.join(h).ok());
                let canon_away =
                    canonical.is_some_and(|u| c.normalize_site_url(u.as_str()) != *effective);
                let add_edge = |url: Url, evidence: &dyn Fn() -> Value| -> anyhow::Result<()> {
                    if url.host_str() != base.host_str() {
                        return Ok(());
                    }
                    let target = c.normalize_site_url(url.as_str());
                    if *effective != target {
                        db.prepare_cached("INSERT OR IGNORE INTO adj VALUES(?1,?2)")?
                            .execute(params![effective, target])?;
                        if from != target
                            && db
                                .prepare_cached("SELECT 1 FROM audited WHERE url=?1")?
                                .exists([&target])?
                        {
                            db.prepare_cached("INSERT INTO edges VALUES(?1,?2)")?
                                .execute(params![target, serde_json::to_string(&evidence())?])?;
                            db.prepare_cached("INSERT OR IGNORE INTO parents VALUES(?1,?2)")?
                                .execute(params![target, effective])?;
                        }
                    }
                    Ok(())
                };
                if p["crawlLinks"].is_array() || p["_sonjooAnchorPage"].is_u64() {
                    // Rendered-only anchors do not carry language metadata. Use
                    // the source DOM when the same destination and label appeared there.
                    db.execute("DELETE FROM english", [])?;
                    if c.rule_enabled("links-inbound-anchor-text") {
                        let mut stage =
                            db.prepare_cached("INSERT OR IGNORE INTO english VALUES(?1,?2)")?;
                        for (url, link) in crate::context::discovery_links(
                            &doc,
                            crate::context::discovery_base(&doc, &base),
                        ) {
                            if url.as_str().len() <= crate::context::MAX_URL_BYTES
                                && crate::context::declared_language(link)
                                    .is_some_and(|id| id.language.as_str() == "en")
                            {
                                stage
                                    .execute(params![url.as_str(), cut(&anchor_text(link), 200)])?;
                            }
                        }
                    }
                    let mut english =
                        db.prepare_cached("SELECT 1 FROM english WHERE href=?1 AND label=?2")?;
                    crate::peers::Peers::visit_anchors(Some(c), &p, |link| {
                        let Some(href) = link["href"].as_str() else {
                            return Ok(());
                        };
                        let Ok(url) = crate::context::validate_url(href) else {
                            return Ok(());
                        };
                        let label = link["text"].as_str().unwrap_or("");
                        let english_source = english.exists([href, label])?;
                        add_edge(url, &|| {
                            json!({
                                    "from":effective,"anchor":link["text"],"nofollow":link["isNoFollow"],
                                    "chrome":link["inChrome"],"canonicalized":canon_away,
                                    "englishSource":english_source
                            })
                        })
                    })?;
                    continue;
                }
                for (url, link) in crate::context::discovery_links(
                    &doc,
                    crate::context::discovery_base(&doc, &base),
                ) {
                    add_edge(
                        url,
                        &|| json!({"from":effective,"anchor":cut(&anchor_text(link),200),"nofollow":has_link_rel(link, "nofollow"),"chrome":link.ancestors().filter_map(ElementRef::wrap).any(|a|["nav","header","footer"].contains(&a.value().name())||[Some("navigation"),Some("banner"),Some("contentinfo")].contains(&a.value().attr("role"))),"canonicalized":canon_away,"englishSource":crate::context::declared_language(link).is_some_and(|id| id.language.as_str() == "en")}),
                    )?;
                }
            }
            // Indexed minimum-depth queue. A redirect costs zero clicks, each
            // outgoing anchor costs one. Only settle a URL at its least distance.
            if !entry.is_empty() {
                db.execute("INSERT INTO paths(url,depth) VALUES(?1,0)", [&entry])?;
                let mut pop=db.prepare("UPDATE paths SET done=1 WHERE url=(SELECT url FROM paths WHERE done=0 ORDER BY depth LIMIT 1) RETURNING url,depth")?;
                let mut go=db.prepare("INSERT INTO paths(url,depth) SELECT dst,?2 FROM redirects WHERE src=?1
               ON CONFLICT(url) DO UPDATE SET depth=excluded.depth WHERE excluded.depth<paths.depth")?;
                let mut click=db.prepare("INSERT INTO paths(url,depth) SELECT dst,?2 FROM adj WHERE src=?1
               ON CONFLICT(url) DO UPDATE SET depth=excluded.depth WHERE excluded.depth<paths.depth")?;
                while let Some((url, d)) = pop
                    .query_row([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?)))
                    .optional()?
                {
                    go.execute(params![url, d])?;
                    click.execute(params![
                        url,
                        d.checked_add(1)
                            .ok_or_else(|| anyhow::anyhow!("Click depth overflow"))?
                    ])?;
                }
            }
            Ok(())
        });
        Self {
            entry,
            sitemap_only: first["sitemapOnly"] == true,
            db,
        }
    }

    fn stats(&self, url: &str) -> InboundStats {
        self.db.read(|db|{
            let mut stats=InboundStats {
            outbound: db.prepare_cached("SELECT count(*) FROM adj WHERE src=coalesce((SELECT dst FROM redirects WHERE src=?1),?1)")?.query_row([url],|r|r.get(0))?,
            parents: db.prepare_cached("SELECT count(*) FROM parents WHERE dst=?1")?.query_row([url],|r|r.get(0))?,
                ..Default::default()
            };
            let mut sources=db.prepare_cached("SELECT src FROM parents WHERE dst=?1 ORDER BY rowid LIMIT 5")?;
            let mut rows=sources.query([url])?;
            while let Some(row)=rows.next()?{stats.examples.push(row.get(0)?);}
            let mut stmt=db.prepare_cached("SELECT data FROM edges WHERE dst=?1 ORDER BY rowid")?;
            let mut edges=stmt.query([url])?;
            while let Some(row)=edges.next()?{
                let v:Value=serde_json::from_str(row.get_ref(0)?.as_str()?)?;
                stats.total+=1;
                stats.editorial+=usize::from(v["chrome"]==false);
                stats.canonicalized+=usize::from(v["canonicalized"]==true);
                if v["nofollow"]==true {
                    stats.nofollow+=1;
                    if stats.no_examples.len()<5{stats.no_examples.push(v["from"].clone());}
                }else{
                    stats.equity+=usize::from(v["canonicalized"]!=true);
                    stats.unknown_language|=v["englishSource"]!=true;
                    if anchor_generic(v["anchor"].as_str().unwrap_or(""),v["englishSource"]==true){
                        stats.generic+=1;
                        if stats.anchors.len()<5{stats.anchors.push(json!({"from":v["from"],"anchor":v["anchor"]}));}
                    }
                    if stats.first.is_null(){stats.first=v;}
                }
            }
            Ok(stats)
        })
    }
}

#[derive(Default)]
struct InboundStats {
    parents: usize,
    outbound: usize,
    total: usize,
    nofollow: usize,
    editorial: usize,
    canonicalized: usize,
    equity: usize,
    generic: usize,
    unknown_language: bool,
    examples: Vec<String>,
    no_examples: Vec<Value>,
    anchors: Vec<Value>,
    first: Value,
}

fn link_depth_finding(graph: &InboundGraph, url: &str, page_count: usize) -> Value {
    let rule = "links-depth";
    let Some(depth) = graph.distance_for(url) else {
        return not_measured(
            rule,
            "No link path from the entry point was observed",
            json!({"url":url}),
            "",
        );
    };
    let mut details =
        json!({"depth":depth,"entryUrl":graph.entry,"maxRecommended":3,"pagesCrawled":page_count});
    match depth {
        0 => pass(rule, "Crawl entry point (depth 0)", details),
        1..=3 => pass(
            rule,
            format!("Page is {depth} click(s) from the entry point"),
            details,
        ),
        4..=5 => warn(
            rule,
            format!("Page is {depth} clicks from the entry point (more than the recommended 3)"),
            details,
        ),
        _ => {
            details["impact"] = json!(
                "The observed link path requires more steps from the entry page. A relevant link from a closer page can make this URL easier to reach."
            );
            fail(
                rule,
                format!(
                    "Page is {depth} clicks from the entry point, well beyond the 3-click guideline"
                ),
                details,
            )
        }
    }
}

fn inbound(c: &Context) -> Vec<Value> {
    let ids = [
        "links-depth",
        "links-orphan-pages",
        "links-inbound-all-nofollow",
        "links-inbound-mixed-follow",
        "links-inbound-low-quality",
        "links-inbound-anchor-text",
        "links-weak-inbound",
        "links-chrome-inbound",
    ];
    let Some(graph) = InboundGraph::shared(c) else {
        return ids.into_iter().map(|id|not_measured(id,match id{"links-depth"=>"Click depth needs the site-wide link graph - run with --crawl to measure it","links-orphan-pages"=>"Inbound link counting needs the site-wide link graph - run with --crawl to build it",_=>"Inbound link analysis needs the site-wide link graph - run with --crawl to build it"},Value::Null,"needs-crawl")).collect();
    };
    let current = c.normalize_site_url(c.url.as_str());
    let entry = graph.entry.as_str();
    let count = c.peer_count();
    let stats = graph.stats(&current);
    let from = stats.parents;
    let outbound = stats.outbound;
    let mut r = vec![link_depth_finding(&graph, &current, count)];
    let rule = "links-orphan-pages";
    let mut details = json!({"inboundLinkCount":from,"outboundInternalLinkCount":outbound,"pagesCrawled":count,"linkedFrom":stats.examples});
    r.push(if let Some((message, reason)) = crate::rules::group1::orphan_url_ineligibility(c) {
        not_measured(rule, message, details, reason)
    } else if graph.sitemap_only {
        not_measured(rule,"Orphan status requires a linked crawl from a known entry page",details,"needs-crawl")
    } else if current == entry {
        pass(rule, "Crawl entry point - pages inside the crawl are not expected to link back to where it started", details)
    } else if count < 2 {
        not_measured(rule, "Only one page was crawled, which is too few to measure inbound linking", details, "")
    } else if from==0 && c.peer_at(0).as_ref().is_some_and(|page| {
        page["linkedGraphIncomplete"] == true && page["linkedGraphEntry"].is_string()
    }) {
        not_measured(rule, "No inbound links were observed in the incomplete crawl", details, "could-not-verify")
    } else {
        match from {
            0 => {
                details["impact"] = json!("No inspected page linked to this URL. If it should be reachable from within the site, provide a link from a relevant page and check whether other sections were outside this audit.");
                fail(rule, format!("No internal links to this URL were observed across {count} checked pages"), details)
            }
            1 => {
                details["singleReferrer"] = json!(true);
                pass(rule, "One inspected page links to this URL. Consider an additional relevant internal link.", details)
            }
            count => pass(rule, format!("{count} inspected pages link to this URL"), details),
        }
    });
    let nofollow = stats.nofollow;
    let followed = stats.total - nofollow;
    for id in [
        "links-inbound-all-nofollow",
        "links-inbound-mixed-follow",
        "links-inbound-low-quality",
        "links-inbound-anchor-text",
    ] {
        if stats.total == 0 {
            r.push(pass(id,"No inbound internal links - inbound link counting is covered by links-orphan-pages",Value::Null));
            continue;
        }
        let mut d = json!({"inboundEdgeCount":stats.total,"nofollowCount":nofollow,"followedCount":followed});
        match id {
            "links-inbound-all-nofollow" => {
                r.push(if nofollow==stats.total{d["suggestion"]=json!("If these pages should pass ranking signal, remove nofollow from the internal links pointing here");warn(id,format!("All {} inbound internal link(s) are nofollow, so no link equity reaches this page",stats.total),d)}else{pass(id,format!("{} of {} inbound internal link(s) are followed",followed,stats.total),d)});
            }
            "links-inbound-mixed-follow" => {
                d["nofollowFrom"] = json!(stats.no_examples);
                r.push(if nofollow>0&&followed!=0{d["suggestion"]=json!("Decide whether internal links to this page should be nofollowed and apply it consistently");warn(id,format!("Receives both followed ({}) and nofollowed ({nofollow}) internal links",followed),d)}else{pass(id,if nofollow==0{format!("All {} inbound internal link(s) are followed",stats.total)}else{"All inbound internal links are nofollow - covered by links-inbound-all-nofollow".into()},d)});
            }
            "links-inbound-low-quality" => {
                let canonicalized = stats.canonicalized;
                let equity = stats.equity;
                let mut d = json!({"inboundEdgeCount":stats.total,"nofollowCount":nofollow,"canonicalizedSourceCount":canonicalized,"equityPassingCount":equity});
                r.push(if equity==0{d["suggestion"]=json!("Earn followed links from indexable, self-canonical pages so this URL receives internal link equity");warn(id,"No inbound internal link passes link equity - every link is nofollow or from a page canonicalized elsewhere",d)}else{pass(id,format!("{equity} of {} inbound internal link(s) pass link equity",stats.total),d)});
            }
            _ => {
                if followed == 0 {
                    r.push(pass(id,"No followed inbound internal links - covered by links-inbound-all-nofollow",Value::Null));
                    continue;
                }
                let generic = stats.generic;
                let mut d = json!({"followedInboundCount":followed,"genericAnchorCount":generic,"genericAnchors":stats.anchors});
                r.push(if generic == followed {
                    d["suggestion"] = json!("Use descriptive anchor text on the internal links pointing here.");
                    warn(id, format!("All {} followed inbound links have empty or generic anchors", followed), d)
                } else if stats.unknown_language {
                    not_measured(id, "Some inbound anchor wording could not be assessed from the source language evidence", d, "could-not-verify")
                } else {
                    pass(id, format!("{} of {} followed inbound links have no supported generic wording indicators", followed - generic, followed), d)
                });
            }
        }
    }
    r.push(if current==entry{pass("links-weak-inbound","The crawl entry URL is not judged for a single inbound link",json!({"inbound":stats.total}))}else if followed==1{warn("links-weak-inbound","Only one dofollow internal link points at this page",json!({"from":stats.first["from"],"anchor":stats.first["anchor"],"recommendation":"Add another followed internal link from a relevant page."}))}else{pass("links-weak-inbound",if followed==0{"No dofollow inbound links (orphan rules cover that case)".into()}else{format!("{} dofollow inbound links",followed)},json!({"followed":followed}))});
    let editorial = stats.editorial;
    r.push(if stats.total==0{pass("links-chrome-inbound","No inbound links to classify (orphan rules cover that case)",json!({"inbound":0}))}else if editorial>0{pass("links-chrome-inbound",format!("{editorial} inbound link(s) sit outside site chrome"),json!({"editorial":editorial,"inbound":stats.total}))}else{warn("links-chrome-inbound","Every inbound internal link is in the nav, header, or footer",json!({"inbound":stats.total,"recommendation":"Link to this page from body copy on a relevant page, not only from sitewide chrome."}))});
    r
}

fn bytes(n: usize) -> String {
    if n < 1024 {
        format!("{n}B")
    } else if n < 1024 * 1024 {
        format!("{}KB", (n as f64 / 1024.).round())
    } else {
        format!("{:.1}MB", n as f64 / 1024. / 1024.)
    }
}
fn comma(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',')
        }
        out.push(c)
    }
    out
}
fn short_selector(e: ElementRef<'_>) -> String {
    let tag = e.value().name();
    if let Some(id) = e.value().attr("id")
        && !id.is_empty()
    {
        return format!("{tag}#{id}");
    }
    if let Some(class) = e.value().attr("class").and_then(|s| s.split(' ').next())
        && !class.is_empty()
    {
        return format!("{tag}.{class}");
    }
    tag.into()
}
fn perf(c: &Context) -> Vec<Value> {
    let mut r = vec![];
    r.extend(vitals(c));
    let nodes = c.select("body *");
    let mut depth = 0;
    let mut children = 0;
    let mut deepest = String::new();
    let mut widest = String::new();
    for e in &nodes {
        let d = e
            .ancestors()
            .filter_map(ElementRef::wrap)
            .take_while(|p| p.value().name() != "html")
            .count();
        if d > depth {
            depth = d;
            deepest = short_selector(*e);
        }
        let n = e.children().filter_map(ElementRef::wrap).count();
        if n > children {
            children = n;
            widest = short_selector(*e);
        }
    }
    let mut issues = vec![];
    let mut status = "pass";
    if nodes.len() > 800 {
        issues.push(format!(
            "{} DOM nodes (recommended: <800)",
            comma(nodes.len())
        ));
        status = if nodes.len() > 1500 { "fail" } else { "warn" };
    }
    if depth > 48 {
        issues.push(format!("Max depth: {depth} (recommended: <32)"));
        status = "fail"
    } else if depth > 32 {
        issues.push(format!("Max depth: {depth} at {deepest}"));
        if status == "pass" {
            status = "warn";
        }
    }
    if children > 60 {
        issues.push(format!(
            "Max children: {children} in {widest} (recommended: <60)"
        ));
        if status == "pass" {
            status = "warn";
        }
    }
    r.push(emit("perf-dom-size",status,match status{"fail"=>format!("DOM size is too large: {}",issues.join("; ")),"warn"=>format!("DOM size could be optimized: {}",issues.join("; ")),_=>format!("DOM size is optimal ({} nodes, depth {depth})",comma(nodes.len()))},json!({"totalNodes":nodes.len(),"maxDepth":depth,"maxChildren":children,"deepestSelector":deepest,"widestSelector":widest,"thresholds":{"nodes":{"good":800,"warning":1500},"depth":{"good":32,"warning":48},"children":{"good":60}}})));
    let styles = c.select("style");
    let cssurls: Vec<_> = c
        .select("link[rel=\"stylesheet\"]")
        .iter()
        .filter_map(|e| e.value().attr("href"))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let csskb = (styles
        .iter()
        .map(|e| len(&e.text().collect::<String>()))
        .sum::<usize>() as f64
        / 1024.)
        .round() as usize;
    let mut issues = vec![];
    let mut status = "pass";
    if cssurls.len() > 6 {
        issues.push(format!(
            "{} external CSS files (recommended: <=3)",
            cssurls.len()
        ));
        status = "fail"
    } else if cssurls.len() > 3 {
        issues.push(format!(
            "{} external CSS files - consider bundling",
            cssurls.len()
        ));
        status = "warn"
    }
    if csskb > 100 {
        issues.push(format!("{csskb}KB inline CSS (recommended: <50KB)"));
        status = "fail"
    } else if csskb > 50 {
        issues.push(format!(
            "{csskb}KB inline CSS - consider extracting to external file"
        ));
        if status == "pass" {
            status = "warn"
        }
    }
    let summary = if cssurls.is_empty() {
        "No external CSS files (inline only)".into()
    } else {
        format!("{} CSS file(s), {csskb}KB inline", cssurls.len())
    };
    r.push(emit("perf-css-file-size",status,match status{"fail"=>format!("CSS optimization needed: {}",issues.join("; ")),"warn"=>format!("CSS could be optimized: {}",issues.join("; ")),_=>format!("CSS is well optimized: {summary}")},json!({"externalCssCount":cssurls.len(),"externalCssUrls":cssurls.iter().take(10).collect::<Vec<_>>(),"inlineStyleCount":styles.len(),"inlineCssKb":csskb,"hasPreloadCss":c.count("link[rel=\"preload\"][as=\"style\"]")>0,"thresholds":{"externalFiles":{"good":3,"warning":6},"inlineCssKb":{"good":50,"warning":100}}})));
    r.push(font_loading(c));
    r.push(preconnect(c));
    r.push(render_blocking(c));
    let total = c.images.len();
    let above: Vec<_> = c.images.iter().take(3).collect();
    let lazy = above.iter().filter(|i| i.is_lazy_loaded).count();
    let first = above.first().is_some_and(|i| i.is_lazy_loaded);
    let d = json!({"aboveFoldImages":above.iter().map(|i|json!({"src":i.src,"isLazy":i.is_lazy_loaded})).collect::<Vec<_>>(),"lazyAboveFoldCount":lazy,"firstImageLazy":first,"totalImages":total,"aboveFoldThreshold":3});
    r.push(if total == 0 {
        pass(
            "perf-lazy-above-fold",
            "No images found on page",
            json!({"aboveFoldImages":[],"totalImages":0}),
        )
    } else if first {
        fail(
            "perf-lazy-above-fold",
            "Hero image has loading=\"lazy\" - this delays LCP",
            d,
        )
    } else if lazy > 0 {
        warn(
            "perf-lazy-above-fold",
            format!("{lazy} above-fold image(s) have loading=\"lazy\""),
            d,
        )
    } else {
        pass(
            "perf-lazy-above-fold",
            if above.len() < 3 {
                format!("{} image(s) correctly without lazy loading", above.len())
            } else {
                "First 3 images correctly without lazy loading".into()
            },
            d,
        )
    });
    r.push(lcp_hints(c));
    let encoding = c
        .header("content-encoding")
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let matched = encoding
        .split(',')
        .map(str::trim)
        .find(|s| ["gzip", "br", "deflate", "zstd"].contains(s));
    let d = json!({"contentEncoding":if encoding.is_empty(){"none"}else{&encoding},"supportedEncodings":["gzip","br","deflate","zstd"]});
    r.push(if encoding.is_empty() {
        warn(
            "perf-text-compression",
            "No text compression detected — page may load slowly without gzip or Brotli",
            d,
        )
    } else if let Some(m) = matched {
        let mut d = d;
        d["detectedEncoding"] = json!(m);
        pass(
            "perf-text-compression",
            format!("Text compression enabled ({m})"),
            d,
        )
    } else {
        warn(
            "perf-text-compression",
            format!(
                "Unrecognized content-encoding \"{encoding}\" — expected gzip, br, deflate, or zstd"
            ),
            d,
        )
    });
    let mut d = json!({"contentEncoding":if encoding.is_empty(){"none"}else{&encoding}});
    r.push(if encoding.is_empty() {
        warn(
            "perf-brotli",
            "No compression detected — consider enabling Brotli for optimal transfer size",
            d,
        )
    } else if encoding.split(',').any(|s| s.trim() == "br") {
        pass(
            "perf-brotli",
            "Brotli compression is active — optimal text compression",
            d,
        )
    } else if encoding.split(',').any(|s| s.trim() == "gzip") {
        d["currentEncoding"] = json!("gzip");
        d["recommendation"] = json!("br");
        warn(
            "perf-brotli",
            "Using gzip but not Brotli — Brotli gives ~15-20% better compression for text assets",
            d,
        )
    } else {
        warn(
            "perf-brotli",
            format!(
                "Using \"{encoding}\" compression — consider Brotli for better compression ratios"
            ),
            d,
        )
    });
    let cc = c.header("cache-control").unwrap_or("").to_lowercase();
    let expires = c.header("expires").unwrap_or("");
    let etag = c.header("etag").unwrap_or("");
    let modified = c.header("last-modified").unwrap_or("");
    let mut d = json!({"cacheControl":if cc.is_empty(){"not set"}else{&cc},"expires":if expires.is_empty(){"not set"}else{expires},"etag":if etag.is_empty(){"not set"}else{"present"},"lastModified":if modified.is_empty(){"not set"}else{modified}});
    let age = max_age(&cc);
    r.push(
        if cc.is_empty() && expires.is_empty() && etag.is_empty() && modified.is_empty() {
            warn(
                "perf-cache-policy",
                "No caching headers found — browsers cannot cache this response efficiently",
                d,
            )
        } else if cc.contains("no-store") || cc.contains("no-cache") {
            pass(
                "perf-cache-policy",
                format!("Cache policy set to \"{cc}\" — appropriate for dynamic HTML content"),
                d,
            )
        } else if age >= 0 {
            d["maxAgeSeconds"] = json!(age);
            pass(
                "perf-cache-policy",
                if age == 0 {
                    "Cache-control set with max-age=0 — revalidation required on every request"
                        .into()
                } else {
                    format!("Cache policy configured with max-age={age}s")
                },
                d,
            )
        } else if !etag.is_empty() || !modified.is_empty() {
            let mut v = vec![];
            if !etag.is_empty() {
                v.push("ETag")
            }
            if !modified.is_empty() {
                v.push("Last-Modified")
            }
            pass(
                "perf-cache-policy",
                format!("Validation caching enabled ({})", v.join(", ")),
                d,
            )
        } else if !expires.is_empty() {
            pass(
                "perf-cache-policy",
                format!("Cache expiry set via Expires header: {expires}"),
                d,
            )
        } else {
            warn(
                "perf-cache-policy",
                "Cache-control header present but no effective caching directives found",
                d,
            )
        },
    );
    let alt = c.header("alt-svc").unwrap_or("");
    let mut d = json!({"altSvc":if alt.is_empty(){"not set"}else{alt}});
    let protocols = alt.split(',').filter_map(|alternative| {
        alternative
            .split_once('=')
            .map(|(protocol, _)| protocol.trim())
    });
    let advertised = protocols
        .filter(|protocol| matches!(*protocol, "h2" | "h3"))
        .max();
    if let Some(protocol) = advertised {
        d["advertisedProtocol"] = json!(protocol);
    }
    let peer = c.rule_enabled("perf-http2").then(|| c.tls_peer()).flatten();
    r.push(if let Some(peer) = peer {
        d["source"] = json!("verified-tls-alpn");
        d["protocol"] = json!(peer.alpn);
        if peer.alpn.as_deref() == Some("h2") {
            pass("perf-http2", "The audited HTTPS endpoint negotiated HTTP/2 in the ALPN probe", d)
        } else {
            warn("perf-http2", "The audited HTTPS endpoint did not negotiate HTTP/2 when it was offered", d)
        }
    } else if let Some(protocol) = advertised {
        d["protocol"] = json!(protocol);
        not_measured(
            "perf-http2",
            format!("The server advertises {protocol} as an alternative service; the negotiated protocol was not measured"),
            d,
            "could-not-verify",
        )
    } else {
        not_measured(
            "perf-http2",
            "The negotiated HTTP protocol was not measured and no HTTP/2 or HTTP/3 alternative service was advertised",
            d,
            "could-not-verify",
        )
    });
    let time = c.response_time_ms;
    let d = json!({"responseTimeMs":time,"thresholds":{"good":500,"warning":1000}});
    r.push(if time>1000.{fail("perf-response-time",format!("Response time is {time}ms (threshold: 1000ms) — consider server-side optimizations, caching, or a CDN"),d)}else if time>500.{warn("perf-response-time",format!("Response time is {time}ms (recommended: <500ms) — may impact user experience"),d)}else{pass("perf-response-time",format!("Response time is {time}ms — within optimal range"),d)});
    let size = c.html.len();
    let d = json!({"htmlBytes":size,"htmlSize":bytes(size),"externalScripts":c.count("script[src]"),"externalStylesheets":c.count("link[rel=\"stylesheet\"]"),"imageCount":c.count("img"),"thresholds":{"good":"100KB","warning":"300KB"}});
    r.push(if size>307200{fail("perf-page-weight",format!("HTML document is {} (recommended: <100KB) — consider reducing inline content, splitting pages, or lazy loading",bytes(size)),d)}else if size>102400{warn("perf-page-weight",format!("HTML document is {} (recommended: <100KB) — consider externalizing inline resources",bytes(size)),d)}else{pass("perf-page-weight",format!("HTML document is {} — within optimal range",bytes(size)),d)});
    let scripts: Vec<_> = c
        .select("script:not([src])")
        .into_iter()
        .filter(|e| {
            matches!(
                e.value().attr("type"),
                None | Some("")
                    | Some("text/javascript")
                    | Some("module")
                    | Some("application/javascript")
            )
        })
        .map(|e| e.text().collect::<String>())
        .filter(|s| !s.trim().is_empty())
        .collect();
    let size: usize = scripts.iter().map(String::len).sum();
    let largest = scripts.iter().map(String::len).max().unwrap_or(0);
    let d = json!({"totalBytes":size,"totalSize":bytes(size),"inlineScriptCount":scripts.len(),"largestScriptBytes":largest,"largestScriptSize":bytes(largest),"thresholds":{"good":"50KB","warning":"150KB"}});
    r.push(if size>153600{fail("perf-js-file-size",format!("Total inline JavaScript is {} across {} script(s) (recommended: <50KB) — externalize large scripts for caching",bytes(size),scripts.len()),d)}else if size>51200{warn("perf-js-file-size",format!("Total inline JavaScript is {} across {} script(s) (recommended: <50KB) — consider externalizing",bytes(size),scripts.len()),d)}else{pass("perf-js-file-size",if scripts.is_empty(){"No inline JavaScript found".into()}else{format!("Inline JavaScript is {} across {} script(s) — within optimal range",bytes(size),scripts.len())},d)});
    r.push(minify(c, false));
    r.push(minify(c, true));
    r.extend(perf_media(c));
    r.extend(asset_rules(c));
    r.push(unused_code(c, "js"));
    r.push(unused_code(c, "css"));
    r
}
fn max_age(s: &str) -> i64 {
    compiled_regex(r"(?i)max-age\s*=\s*(\d+)")
        .captures(s)
        .and_then(|c| c[1].parse().ok())
        .unwrap_or(-1)
}
fn vitals(c: &Context) -> Vec<Value> {
    let mut r = vec![];
    for (key, id, label, good, poor, limit) in [
        (
            "lcp",
            "cwv-lcp",
            "Largest Contentful Paint",
            2500.,
            4000.,
            "2.5s",
        ),
        (
            "cls",
            "cwv-cls",
            "Cumulative Layout Shift",
            0.1,
            0.25,
            "0.1",
        ),
        (
            "inp",
            "cwv-inp",
            "Interaction to Next Paint",
            200.,
            500.,
            "200ms",
        ),
        (
            "ttfb",
            "cwv-ttfb",
            "Time to First Byte",
            800.,
            1800.,
            "800ms",
        ),
        (
            "fcp",
            "cwv-fcp",
            "First Contentful Paint",
            1800.,
            3000.,
            "1.8s",
        ),
    ] {
        let metric = key.to_uppercase();
        let val = c.cwv.as_ref().and_then(|c| c[key].as_f64());
        let Some(value) = val else {
            if let Some(profile) = c
                .render_diagnostics
                .as_ref()
                .and_then(|diagnostics| diagnostics.get("renderingProfile"))
            {
                r.push(not_measured(
                    id,
                    format!("{label} was not measured under the configured Chromium profile"),
                    json!({"metric":metric,"renderingProfile":profile}),
                    "could-not-verify",
                ));
                continue;
            }
            r.push(if key=="inp"{not_measured(id,"INP not measured - it requires real user interaction, which an automated crawl does not perform. Use field data (CrUX or RUM) for INP, or --simulate-interaction for an indicative lab value.",json!({"metric":"INP","reason":"INP requires user interaction and cannot be measured in a lab crawl"}),"could-not-verify")}else{not_measured(id,format!("Could not measure {label}"),json!({"metric":metric,"reason":"Metric not available"}),"could-not-verify")});
            continue;
        };
        if !value.is_finite() || value < 0. {
            r.push(not_measured(
                id,
                format!("The browser returned an invalid {metric} sample"),
                json!({"metric":metric,"value":value}),
                "could-not-verify",
            ));
            continue;
        }
        let formatted = match key {
            "lcp" | "fcp" => format!("{:.2}s", value / 1000.),
            "cls" => format!("{value:.3}"),
            _ => format!("{value}ms"),
        };
        let mut d = json!({"metric":metric,"value":value,"valueFormatted":formatted,"threshold":{"good":good,"poor":poor}});
        if key == "inp" && c.cwv.as_ref().is_some_and(|v| v["inpSynthetic"] == true) {
            d["synthetic"] = json!(true);
            d["reason"] = json!(
                "Measured from a crawler-generated interaction, which reflects one arbitrary element rather than real usage"
            );
            r.push(not_measured(id,format!("INP is {value}ms from a synthetic interaction (indicative only - not real user data)"),d,"synthetic-only"));
            continue;
        }
        let (status, quality) = if value <= good {
            ("pass", format!("good, at or under {limit}"))
        } else if value <= poor {
            (
                "warn",
                format!("needs improvement, should be under {limit}"),
            )
        } else {
            ("fail", format!("poor, should be under {limit}"))
        };
        r.push(emit(
            id,
            status,
            format!("{metric} is {formatted} ({quality})"),
            d,
        ));
    }
    r
}
fn font_loading(c: &Context) -> Value {
    let fonts: Vec<_> = c
        .select("link[rel=\"preload\"][as=\"font\"]")
        .iter()
        .filter_map(|e| e.value().attr("href"))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let google: Vec<_> = c
        .select("link[rel=\"stylesheet\"], link[rel=\"preconnect\"]")
        .iter()
        .filter_map(|e| e.value().attr("href"))
        .filter(|s| s.contains("fonts.googleapis.com") || s.contains("fonts.gstatic.com"))
        .map(|s| json!({"href":s,"hasDisplaySwap":s.contains("display=swap")}))
        .collect();
    let mut with = 0;
    let mut without = 0;
    let mut total=c.count("link[rel=\"preload\"][as=\"font\"], link[href*=\".woff\"], link[href*=\".woff2\"], link[href*=\".ttf\"]");
    let font_faces = compiled_regex(r"@font-face\s*\{[^}]*\}");
    let font_sources = compiled_regex(r"(?i)url\s*\([^)]*\.(woff2?|ttf|otf|eot)");
    for e in c.select("style") {
        let code = e.text().collect::<String>();
        for m in font_faces.find_iter(&code) {
            if re(
                r"(?i)font-display\s*:\s*(swap|optional|fallback|block)",
                m.as_str(),
            ) {
                with += 1;
            } else {
                without += 1;
            }
        }
        total += font_sources.find_iter(&code).count();
    }
    if google.is_empty() && with == 0 && without == 0 && fonts.is_empty() && total == 0 {
        return pass(
            "perf-font-loading",
            "No custom fonts detected",
            json!({"preloadedFonts":[],"googleFontsLinks":[],"fontFacesWithDisplay":0,"fontFacesWithoutDisplay":0}),
        );
    }
    let mut issues = vec![];
    let withoutswap = google
        .iter()
        .filter(|v| v["hasDisplaySwap"] == false)
        .count();
    if withoutswap > 0 {
        issues.push(format!(
            "{withoutswap} Google Fonts URL(s) missing display=swap"
        ))
    }
    if without > 0 {
        issues.push(format!("{without} @font-face rule(s) missing font-display"))
    }
    if fonts.is_empty() && total > 0 {
        issues.push("No fonts are preloaded".into())
    }
    if total > 6 {
        issues.push(format!("{total} font files loaded (consider reducing)"))
    }
    let d = json!({"preloadedFonts":fonts,"googleFontsLinks":google.iter().take(5).collect::<Vec<_>>(),"fontFacesWithDisplay":with,"fontFacesWithoutDisplay":without,"totalFontLinks":total});
    let any = !fonts.is_empty() || google.iter().any(|v| v["hasDisplaySwap"] == true) || with > 0;
    if !any && total > 0 {
        fail(
            "perf-font-loading",
            format!("Font loading not optimized: {}", issues.join("; ")),
            d,
        )
    } else if !issues.is_empty() {
        warn(
            "perf-font-loading",
            format!("Font loading could be improved: {}", issues.join("; ")),
            d,
        )
    } else {
        let mut opts = vec![];
        if !fonts.is_empty() {
            opts.push(format!("{} preloaded", fonts.len()))
        }
        if with > 0 {
            opts.push("font-display set".into())
        }
        if google.iter().all(|v| v["hasDisplaySwap"] == true) {
            opts.push("display=swap".into())
        }
        pass(
            "perf-font-loading",
            format!("Font loading is optimized ({})", opts.join(", ")),
            d,
        )
    }
}
fn preconnect(c: &Context) -> Value {
    let critical = [
        "fonts.googleapis.com",
        "fonts.gstatic.com",
        "www.google-analytics.com",
        "www.googletagmanager.com",
        "connect.facebook.net",
        "platform.twitter.com",
        "cdn.jsdelivr.net",
        "cdnjs.cloudflare.com",
        "unpkg.com",
        "ajax.googleapis.com",
    ];
    let hints: Vec<_> = c
        .select("link[rel=\"preconnect\"]")
        .iter()
        .filter_map(|e| e.value().attr("href"))
        .filter(|s| !s.is_empty())
        .map(|s| {
            Url::parse(s)
                .map(|u| u.origin().ascii_serialization())
                .unwrap_or_else(|_| s.to_string())
        })
        .collect();
    let dns: Vec<_> = c
        .select("link[rel=\"dns-prefetch\"]")
        .iter()
        .filter_map(|e| e.value().attr("href"))
        .filter(|s| !s.is_empty())
        .map(|s| {
            if let Some(s) = s.strip_prefix("//") {
                format!("https://{s}")
            } else {
                s.into()
            }
        })
        .collect();
    let mut third = vec![];
    for (sel, attr) in [
        ("script[src]", "src"),
        ("img[src]", "src"),
        ("link[rel=\"stylesheet\"]", "href"),
        ("iframe[src]", "src"),
    ] {
        for e in c.select(sel) {
            if let Some(raw) = e.value().attr(attr)
                && let Ok(u) = Url::parse("https://example.com").unwrap().join(raw)
                && u.host_str() != Some("example.com")
                && u.origin() != c.url.origin()
            {
                let origin = u.origin().ascii_serialization();
                if !third.contains(&origin) {
                    third.push(origin);
                }
            }
        }
    }
    let existing: Vec<_> = hints
        .iter()
        .cloned()
        .chain(dns.iter().map(|s| {
            Url::parse(s)
                .map(|u| u.origin().ascii_serialization())
                .unwrap_or_else(|_| s.clone())
        }))
        .collect();
    let missing: Vec<_> = third
        .iter()
        .filter(|o| {
            Url::parse(o)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .is_some_and(|h| {
                    critical
                        .iter()
                        .any(|p| h == *p || h.ends_with(&format!(".{p}")))
                })
                && !existing.contains(o)
        })
        .cloned()
        .collect();
    let d = json!({"preconnects":hints,"dnsPrefetches":dns,"thirdPartyOrigins":third.iter().take(10).collect::<Vec<_>>(),"missingPreconnects":missing,"criticalOrigins":critical});
    if third.is_empty() {
        pass("perf-preconnect", "No third-party origins detected", d)
    } else if !missing.is_empty() {
        warn(
            "perf-preconnect",
            format!(
                "Missing preconnect for {} critical origin(s): {}",
                missing.len(),
                missing
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            d,
        )
    } else if !hints.is_empty() || !dns.is_empty() {
        pass(
            "perf-preconnect",
            format!(
                "Preconnect hints configured ({} origin(s))",
                hints.len() + dns.len()
            ),
            d,
        )
    } else {
        pass(
            "perf-preconnect",
            format!(
                "{} third-party origin(s) detected (no critical origins requiring preconnect)",
                third.len()
            ),
            d,
        )
    }
}
fn render_blocking(c: &Context) -> Value {
    let mut blocking = vec![];
    let mut inline = 0;
    let mut large = vec![];
    let mut css = vec![];
    let mut a = 0;
    let mut d = 0;
    let mut m = 0;
    for (sel, head) in [("head script", true), ("body script[src]", false)] {
        for e in c.select(sel).into_iter().filter(|e| is_javascript(*e)) {
            let src = e.value().attr("src").map(str::trim);
            let external = src.is_some_and(|src| !src.is_empty());
            let aa = external && e.value().attr("async").is_some();
            let dd = external && e.value().attr("defer").is_some();
            let mm = e
                .value()
                .attr("type")
                .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("module"));
            a += usize::from(aa);
            d += usize::from(dd);
            m += usize::from(mm);
            if let Some(src) = src {
                if !src.is_empty() && !aa && !dd && !mm {
                    blocking.push(json!({"src":src,"inHead":head}));
                }
            } else if head {
                inline += 1;
                let bytes = e.text().map(str::len).sum::<usize>();
                let kb = (bytes as f64 / 1024.).round() as usize;
                if !mm && kb > 10 {
                    large.push(json!({"size":kb,"sizeBytes":bytes}));
                }
            }
        }
    }
    for e in c.select("head link[rel~=stylesheet i]:not([rel~=alternate i],[disabled])") {
        let href = e.value().attr("href").map(str::trim).unwrap_or_default();
        let media = e
            .value()
            .attr("media")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if !href.is_empty() && matches!(media.as_str(), "" | "all" | "screen") {
            css.push(href.to_owned());
        }
    }
    let inhead = blocking.iter().filter(|v| v["inHead"] == true).count();
    let mut issues = vec![];
    let mut status = "pass";
    if inhead > 2 {
        issues.push(format!("{inhead} render-blocking scripts in <head>"));
        status = "fail"
    } else if inhead > 0 {
        issues.push(format!("{inhead} script(s) in <head> without async/defer"));
        status = "warn"
    }
    if !large.is_empty() {
        let kb: u64 = large.iter().map(|v| v["size"].as_u64().unwrap_or(0)).sum();
        issues.push(format!(
            "{} large inline script(s) ({kb}KB total)",
            large.len()
        ));
        if status == "pass" {
            status = "warn"
        }
    }
    if css.len() > 5 {
        issues.push(format!(
            "{} CSS files in head (consider critical CSS extraction)",
            css.len()
        ));
        if status == "pass" {
            status = "warn"
        }
    }
    let details = json!({"blockingScripts":blocking.iter().take(10).collect::<Vec<_>>(),"inlineScriptsInHead":inline,"largeInlineScripts":large,"potentiallyBlockingCss":css.iter().take(5).collect::<Vec<_>>(),"asyncScripts":a,"deferScripts":d,"moduleScripts":m,"potentiallyBlockingCssCount":css.len()});
    let optimized = a + d + m;
    emit(
        "perf-render-blocking",
        status,
        if status == "fail" {
            format!("Render-blocking resources detected: {}", issues.join("; "))
        } else if status == "warn" {
            format!("Render-blocking resources found: {}", issues.join("; "))
        } else if optimized > 0 {
            format!("No render-blocking scripts ({optimized} async/defer/module)")
        } else if blocking.is_empty() {
            "No external scripts in head".into()
        } else {
            "Scripts properly optimized".into()
        },
        details,
    )
}
fn lcp_hints(c: &Context) -> Value {
    const ID: &str = "perf-lcp-hints";
    if let Some(observed) = c
        .cwv
        .as_ref()
        .and_then(|metrics| metrics.get("lcpCandidate"))
        .filter(|candidate| candidate.is_object())
    {
        let details = json!({"source":"browser-observed","candidate":observed});
        return match observed["type"].as_str() {
            Some("image" | "video-poster" | "background-image") if observed["src"].is_string() => {
                evaluate_lcp_hints(observed, details)
            }
            Some("text" | "video-frame") => not_measured(
                ID,
                "The browser observed an LCP element without an image resource to optimize",
                details,
                "not-applicable",
            ),
            _ => not_measured(
                ID,
                "The browser did not expose an external LCP image resource",
                details,
                "could-not-verify",
            ),
        };
    }
    let preloads: Vec<_> = c
        .select("link[rel=\"preload\"][as=\"image\"]")
        .iter()
        .filter_map(|e| e.value().attr("href"))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let candidate = |e: ElementRef<'_>, selector: &str, kind: &str| {
        let src = e
            .value()
            .attr(if kind == "image" { "src" } else { "poster" })
            .unwrap_or("");
        let priority = if kind == "image" {
            e.value().attr("fetchpriority")
        } else {
            None
        };
        json!({"type":kind,"element":selector,"src":src,"hasPreload":preloads.iter().any(|s|s==src),"hasFetchPriority":priority==Some("high"),"fetchPriority":priority.filter(|s|!s.is_empty()),"isLazyLoaded":kind=="image"&&e.value().attr("loading")==Some("lazy")})
    };
    let mut found = None;
    for sel in [
        "img.hero",
        "img.banner",
        ".hero img",
        ".banner img",
        "header img",
        "[class*=\"hero\"] img",
        "[class*=\"banner\"] img",
        "main > img:first-child",
        "main > figure:first-child img",
        "main > section:first-child img",
    ] {
        if let Some(e) = c.first(sel) {
            found = Some(candidate(e, sel, "image"));
            break;
        }
    }
    if found.is_none()
        && let Some(e) = c.first("img")
    {
        let w = n(e.value().attr("width").map(str::to_string).as_ref());
        let h = n(e.value().attr("height").map(str::to_string).as_ref());
        if w > 400
            || h > 300
            || w == 0
            || re(
                "(?i)hero|banner|featured|cover|main",
                e.value().attr("class").unwrap_or(""),
            )
        {
            found = Some(candidate(e, "img:first", "image"));
        }
    }
    if found.is_none()
        && let Some(e) = c.first("video[poster]")
    {
        found = Some(candidate(e, "video[poster]", "video-poster"));
    }
    let details = json!({
        "source":"html-estimate","candidate":found,
        "preloadedImages":preloads.iter().take(5).collect::<Vec<_>>()
    });
    let Some(candidate) = found else {
        return not_measured(
            ID,
            "No LCP image could be estimated from the HTML",
            details,
            "needs-render",
        );
    };
    let mut result = evaluate_lcp_hints(&candidate, details);
    result["advisory"] = json!(true);
    result["message"] = json!(format!(
        "HTML estimate · {}. Render the page to verify its LCP element.",
        result["message"].as_str().unwrap_or_default()
    ));
    result
}

fn evaluate_lcp_hints(candidate: &Value, details: Value) -> Value {
    const ID: &str = "perf-lcp-hints";
    let element = candidate["element"].as_str().unwrap_or("image");
    if candidate["isLazyLoaded"] == true {
        return fail(
            ID,
            format!("LCP image ({element}) uses lazy loading"),
            details,
        );
    }
    if candidate["hasPreload"] != true && candidate["hasFetchPriority"] != true {
        return warn(
            ID,
            format!("LCP image ({element}) has no matching image preload or high fetch priority"),
            details,
        );
    }
    pass(
        ID,
        format!("LCP image ({element}) has a matching preload or high fetch priority"),
        details,
    )
}
fn unsized_reason(n: usize, noun: &str) -> String {
    format!(
        "{n} {noun}(s) were served without a content-length header (chunked or HTTP/2 framing), so their size could not be read"
    )
}
fn asset_size(a: &Value) -> Option<usize> {
    if a["statusCode"] == 206 || a["failed"] == true {
        return None;
    }
    let headers = &a["headers"];
    if let Some(size) = headers["content-length"]
        .as_str()
        .and_then(|s| s.trim().parse().ok())
    {
        return Some(size);
    }
    // Chromium receives decoded bodies. Only an identity body also gives the
    // transfer size. A zero capture can be a HEAD response.
    if headers["content-encoding"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && !s.eq_ignore_ascii_case("identity"))
    {
        return None;
    }
    usize::try_from(a["bodyBytes"].as_u64()?)
        .ok()
        .filter(|n| *n > 0)
}
fn asset_ok(a: &Value) -> bool {
    a["statusCode"]
        .as_u64()
        .is_some_and(|s| (200..300).contains(&s))
}
fn minification_whitespace(code: &str) -> usize {
    code.bytes()
        .filter(|byte| matches!(byte, b'\n' | b'\t'))
        .count()
        + compiled_regex(" {2,}")
            .find_iter(code)
            .map(|run| run.len() - 1)
            .sum::<usize>()
}
fn minify(c: &Context, js: bool) -> Value {
    let id = if js {
        "perf-minify-js"
    } else {
        "perf-minify-css"
    };
    let label = if js { "JavaScript" } else { "CSS" };
    let tag = if js { "script" } else { "style" };
    let key = if js {
        "scriptTagCount"
    } else {
        "styleTagCount"
    };
    let mut count = 0;
    let mut code = String::new();
    for e in c.select(if js { "script:not([src])" } else { "style" }) {
        if js && !is_javascript(e) {
            continue;
        }
        if !js
            && e.value().attr("type").is_some_and(|media| {
                !media.trim().is_empty() && !media.trim().eq_ignore_ascii_case("text/css")
            })
        {
            continue;
        }
        let s = e.text().collect::<String>();
        if !s.trim().is_empty() {
            count += 1;
            code.push_str(&s);
        }
    }
    let size = code.len();
    let mut d =
        json!({"totalBytes":size,"thresholds":{"minBytesToCheck":500,"whitespaceRatio":0.15}});
    d[key] = json!(count);
    let mut message;
    let mut status = "pass";
    if size <= 500 {
        message = if count == 0 {
            format!("No inline {label} found")
        } else {
            format!("Inline {label} is minimal ({size} bytes across {count} <{tag}> tag(s))")
        };
    } else {
        let waste = minification_whitespace(&code);
        let ratio = waste as f64 / size as f64;
        d["whitespaceRatio"] = json!((ratio * 1000.).round() / 1000.);
        let (comments, comment_whitespace) = if js {
            compiled_regex(
                r#"//[^\r\n]*|(?P<block>/\*(?s:.*?)\*/)|"(?:[^"\\]|\\(?s:.))*"|'(?:[^'\\]|\\(?s:.))*'|`(?:[^`\\]|\\(?s:.))*`"#,
            )
            .captures_iter(&code)
            .filter_map(|capture| capture.name("block"))
            .fold((0, 0), |(comments, whitespace), block| {
                (comments + block.len(), whitespace + minification_whitespace(block.as_str()))
            })
        } else {
            (0, 0)
        };
        if js {
            d["blockCommentBytes"] = json!(comments)
        }
        if ratio > 0.15 || comments > 0 {
            status = "warn";
            let mut reasons = vec![];
            if ratio > 0.15 {
                reasons.push(format!("~{}% whitespace", (ratio * 100.).round()))
            }
            if comments > 0 {
                reasons.push(format!("{comments} bytes in block comments"))
            }
            let savings = waste - comment_whitespace + comments;
            d["estimatedSavingsBytes"] = json!(savings);
            message = format!(
                "Inline {label} appears unminified ({size} bytes, {}) — minification could save ~{savings} bytes",
                reasons.join(", ")
            );
        } else {
            message = format!(
                "Inline {label} is minified ({size} bytes, {}% whitespace)",
                (ratio * 100.).round()
            );
        }
    }
    if let Some(assets) = &c.assets {
        let kind = if js { "script" } else { "stylesheet" };
        let noun = kind;
        let candidates: Vec<_> = assets
            .iter()
            .filter(|a| {
                a["resourceType"] == kind
                    && asset_ok(a)
                    && !a["url"]
                        .as_str()
                        .and_then(|source| Url::parse(source).ok())
                        .is_some_and(|url| {
                            url.path_segments()
                                .and_then(|mut segments| segments.next_back())
                                .is_some_and(|filename| {
                                    filename.to_ascii_lowercase().contains(".min.")
                                })
                        })
            })
            .collect();
        let unknown: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|a| asset_size(a).is_none())
            .collect();
        let suspects: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|a| asset_size(a).is_some_and(|n| n > 2048))
            .collect();
        if suspects.is_empty() {
            if !unknown.is_empty() && status == "pass" {
                d["unsizedCount"] = json!(unknown.len());
                d["unsized"] = json!(unknown.iter().map(|a| &a["url"]).collect::<Vec<_>>());
                return not_measured(
                    id,
                    format!(
                        "Could not check external {noun} minification — {}. {message}",
                        unsized_reason(unknown.len(), noun)
                    ),
                    d,
                    "could-not-verify",
                );
            }
        } else {
            let mut list = suspects
                .iter()
                .take(5)
                .map(|a| a["url"].as_str().unwrap_or("").to_string())
                .collect::<Vec<_>>()
                .join(", ");
            if suspects.len() > 5 {
                list.push_str(&format!(", and {} more", suspects.len() - 5))
            }
            let additional = if unknown.is_empty() {
                String::new()
            } else {
                format!("; additionally, {}", unsized_reason(unknown.len(), noun))
            };
            let m = format!(
                "{} external {noun}(s) appear unminified (heuristic: >2048 bytes and URL lacks \".min.\" — asset bodies are not inspected): {list}{additional}",
                suspects.len()
            );
            message = if status == "pass" {
                m
            } else {
                format!("{message} — additionally, {m}")
            };
            status = "warn";
            d["externalSuspects"] = json!(suspects.iter().map(|a| &a["url"]).collect::<Vec<_>>());
            d["unsizedCount"] = json!(unknown.len());
        }
    }
    emit(id, status, message, d)
}
fn perf_media(c: &Context) -> Vec<Value> {
    let mut r = vec![];
    let mut detected = vec![];
    for e in c.select("script[src]") {
        let src = e.value().attr("src").unwrap_or("");
        for (pattern, label) in [
            (r"(?i)polyfill\.io", "polyfill.io"),
            (r"(?i)\bcore-js\b", "core-js"),
            (r"(?i)babel-polyfill", "babel-polyfill"),
            (r"(?i)regenerator-runtime", "regenerator-runtime"),
            (r"(?i)\bes5-shim\b", "es5-shim"),
            (r"(?i)\bes6-shim\b", "es6-shim"),
            (r"(?i)\bwhatwg-fetch\b", "whatwg-fetch"),
            (r"(?i)\bpolyfills?[-.]", "polyfill bundle"),
        ] {
            if re(pattern, src) && !detected.iter().any(|v: &Value| v["label"] == label) {
                detected.push(json!({"label":label,"source":src}));
            }
        }
    }
    for e in c.select("script:not([src])") {
        let source = text(e);
        for (pattern, label) in [
            (r"regeneratorRuntime", "regeneratorRuntime"),
            (r"_createClass\s*\(", "Babel _createClass helper"),
            (r"__extends\s*=", "TypeScript __extends helper"),
        ] {
            if re(pattern, &source) && !detected.iter().any(|v| v["label"] == label) {
                detected.push(json!({"label":label,"source":"inline script"}));
            }
        }
    }
    let labels = detected
        .iter()
        .map(|v| v["label"].as_str().unwrap_or(""))
        .collect::<Vec<_>>()
        .join(", ");
    r.push(if detected.is_empty(){pass("perf-legacy-javascript","No legacy polyfills or transpiler runtimes detected",json!({"url":c.url.as_str(),"detected":detected}))}else{warn("perf-legacy-javascript",format!("Legacy JavaScript detected ({labels}). Modern browsers do not need these; consider dropping them from the default bundle."),json!({"url":c.url.as_str(),"detected":detected}))});
    let mut gifs: Vec<String> = c
        .images
        .iter()
        .filter(|i| re(r"(?i)\.gif(\?|$)", &i.src))
        .map(|i| i.src.clone())
        .collect();
    for e in c.select("source[type=\"image/gif\"]") {
        if let Some(s) = e.value().attr("srcset").or_else(|| e.value().attr("src"))
            && !s.is_empty()
            && !gifs.iter().any(|g| g == s)
        {
            gifs.push(s.into());
        }
    }
    let gif_pattern = compiled_regex(r#"(?i)url\s*\(\s*['"]?([^'")]+\.gif[^'")]*)"#);
    for e in c.select("[style*=\".gif\"]") {
        let s = e.value().attr("style").unwrap_or("");
        for m in gif_pattern.captures_iter(s) {
            let u = m[1].split_whitespace().next().unwrap_or("");
            if !gifs.iter().any(|g| g == u) {
                gifs.push(u.into())
            }
        }
    }
    let d = json!({"gifCount":gifs.len(),"gifUrls":gifs.iter().take(5).collect::<Vec<_>>()});
    r.push(if gifs.is_empty(){pass("perf-video-for-animations","No GIF images found — page uses appropriate media formats",d)}else{warn("perf-video-for-animations",format!("Found {} GIF image(s){} — consider using <video> (MP4/WebM) or animated WebP/AVIF for much smaller file sizes",gifs.len(),if gifs.len()>5{" (showing first 5)"}else{""}),d)});
    let mut libraries: Vec<(String, Vec<String>)> = vec![];
    for e in c.select("script[src]") {
        let src = e.value().attr("src").unwrap_or("");
        let file = src
            .split('?')
            .next()
            .unwrap_or("")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_lowercase();
        let label = if file.starts_with("react-dom") {
            Some("react-dom")
        } else if re(r"^react([.-]|$)", &file) {
            Some("react")
        } else if re(r"^jquery([.-]|$)", &file) {
            Some("jquery")
        } else if file.starts_with("lodash") {
            Some("lodash")
        } else if file.starts_with("moment") {
            Some("moment")
        } else if re(r"^vue([.-]|$)", &file) {
            Some("vue")
        } else if file.starts_with("angular") {
            Some("angular")
        } else {
            None
        };
        if let Some(label) = label {
            if let Some((_, list)) = libraries.iter_mut().find(|(k, _)| k == label) {
                if !list.iter().any(|s| s == src) {
                    list.push(src.into())
                }
            } else {
                libraries.push((label.into(), vec![src.into()]));
            }
        }
    }
    let duplicates: Vec<_> = libraries.iter().filter(|(_, v)| v.len() > 1).collect();
    let summary = duplicates
        .iter()
        .map(|(n, s)| format!("{n} ({})", s.len()))
        .collect::<Vec<_>>()
        .join(", ");
    r.push(if duplicates.is_empty(){pass("perf-duplicate-js","No known library is loaded more than once",json!({"libraries":libraries.iter().map(|(k,_)|k).collect::<Vec<_>>()}))}else{let map=duplicates.iter().map(|(k,v)|(k.to_string(),json!(v))).collect::<serde_json::Map<_,_>>();warn("perf-duplicate-js",format!("Library loaded more than once: {summary}"),json!({"duplicates":map,"recommendation":"Keep one script URL per library, and one version of it."}))});
    let mut found = vec![];
    if let Some(header) = c.header("sourcemap").or_else(|| c.header("x-sourcemap"))
        && !header.is_empty()
    {
        found.push(format!("header {header}"));
    }
    let mapping = compiled_regex(r"sourceMappingURL\s*=\s*(\S+)");
    for e in c.select("script") {
        if let Some(m) = mapping.captures(&e.text().collect::<String>())
            && found.len() < 5
        {
            found.push(m[1].to_string());
        }
    }
    r.push(if found.is_empty(){pass("perf-source-maps","No source map reference in the page or response headers",json!({"found":[]}))}else{warn("perf-source-maps",format!("Source map reference exposed: {}",found.iter().take(3).cloned().collect::<Vec<_>>().join(", ")),json!({"found":found,"recommendation":"Stop publishing sourceMappingURL and the SourceMap header on production responses, or restrict the map files."}))});
    r
}
fn asset_rules(c: &Context) -> Vec<Value> {
    let Some(assets) = &c.assets else {
        return [
            (
                "perf-asset-cache-policy",
                "Could not measure static asset cache policies — page was not rendered",
            ),
            (
                "perf-asset-compression",
                "Could not measure text compression of assets — page was not rendered",
            ),
            (
                "perf-image-encoding",
                "Could not measure image encoding — page was not rendered",
            ),
        ]
        .into_iter()
        .map(|(id, msg)| {
            not_measured(
                id,
                msg,
                json!({"reason":"Asset data not available"}),
                "probe-failed",
            )
        })
        .collect();
    };
    let mut r = vec![];
    let statics: Vec<_> = assets
        .iter()
        .filter(|a| {
            ["stylesheet", "script", "image", "font"]
                .contains(&a["resourceType"].as_str().unwrap_or(""))
                && asset_ok(a)
        })
        .collect();
    let mut offenders: Vec<_> = statics
        .iter()
        .filter_map(|a| {
            let age = max_age(a["headers"]["cache-control"].as_str().unwrap_or(""));
            if age < 3600 { Some((a, age)) } else { None }
        })
        .collect();
    offenders.sort_by_key(|(_, age)| *age);
    let mut d = json!({"staticAssetCount":statics.len(),"uncachedCount":offenders.len(),"thresholds":{"minMaxAgeSeconds":3600,"maxListed":5}});
    r.push(if statics.is_empty() {
        pass(
            "perf-asset-cache-policy",
            "No static assets observed during render",
            d,
        )
    } else if offenders.is_empty() {
        pass(
            "perf-asset-cache-policy",
            format!(
                "All {} static asset(s) are cacheable for at least 1h",
                statics.len()
            ),
            d,
        )
    } else {
        let list = offenders
            .iter()
            .take(5)
            .map(|(a, age)| {
                if *age < 0 {
                    format!("{} (no cache-control)", a["url"].as_str().unwrap_or(""))
                } else {
                    format!("{} (max-age={age}s)", a["url"].as_str().unwrap_or(""))
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let suffix = if offenders.len() > 5 {
            format!(", and {} more", offenders.len() - 5)
        } else {
            String::new()
        };
        d["offenders"] = json!(offenders.iter().map(|(a, _)| &a["url"]).collect::<Vec<_>>());
        warn(
            "perf-asset-cache-policy",
            format!(
                "{} of {} static asset(s) lack an efficient cache policy: {list}{suffix}",
                offenders.len(),
                statics.len()
            ),
            d,
        )
    });
    let candidates: Vec<_> = assets
        .iter()
        .filter(|a| {
            let t = a["headers"]["content-type"].as_str().unwrap_or("");
            asset_ok(a)
                && (a["resourceType"] == "stylesheet"
                    || a["resourceType"] == "script"
                    || t.starts_with("text/")
                    || re("javascript|json|xml|svg", t))
                && !re(
                    "(?i)gzip|br|deflate|zstd",
                    a["headers"]["content-encoding"].as_str().unwrap_or(""),
                )
        })
        .collect();
    let unknown: Vec<_> = candidates
        .iter()
        .filter(|a| asset_size(a).is_none())
        .collect();
    let mut uncompressed: Vec<_> = candidates
        .iter()
        .filter(|a| asset_size(a).is_some_and(|n| n > 2048))
        .collect();
    uncompressed.sort_by_key(|a| std::cmp::Reverse(asset_size(a).unwrap_or(0)));
    let mut d = json!({"assetCount":assets.len(),"uncompressedCount":uncompressed.len(),"unsizedCount":unknown.len(),"thresholds":{"minSizeBytes":2048,"maxListed":5}});
    r.push(if !uncompressed.is_empty() {
        let list = uncompressed
            .iter()
            .take(5)
            .map(|a| {
                format!(
                    "{} ({} bytes)",
                    a["url"].as_str().unwrap_or(""),
                    asset_size(a).unwrap_or(0)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let suffix = if uncompressed.len() > 5 {
            format!(", and {} more", uncompressed.len() - 5)
        } else {
            String::new()
        };
        let note = if unknown.is_empty() {
            String::new()
        } else {
            format!(
                "; additionally, {}",
                unsized_reason(unknown.len(), "text asset")
            )
        };
        d["uncompressed"] = json!(uncompressed.iter().map(|a| &a["url"]).collect::<Vec<_>>());
        warn(
            "perf-asset-compression",
            format!(
                "{} text asset(s) served without compression: {list}{suffix}{note}",
                uncompressed.len()
            ),
            d,
        )
    } else if !unknown.is_empty() {
        d["unsized"] = json!(unknown.iter().map(|a| &a["url"]).collect::<Vec<_>>());
        not_measured(
            "perf-asset-compression",
            format!(
                "Could not confirm text compression — {}",
                unsized_reason(unknown.len(), "uncompressed text asset")
            ),
            d,
            "could-not-verify",
        )
    } else {
        pass(
            "perf-asset-compression",
            "All sizable text assets are served with compression",
            d,
        )
    });
    let imgs: Vec<_> = assets
        .iter()
        .filter(|a| a["resourceType"] == "image" && asset_ok(a))
        .collect();
    let legacy: Vec<_> = imgs
        .iter()
        .filter(|a| {
            ["image/bmp", "image/x-ms-bmp", "image/tiff"].contains(
                &a["headers"]["content-type"]
                    .as_str()
                    .unwrap_or("")
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim(),
            ) || re(
                r"(?i)\.(bmp|tiff?)$",
                a["url"]
                    .as_str()
                    .unwrap_or("")
                    .split('?')
                    .next()
                    .unwrap_or(""),
            )
        })
        .collect();
    let unknown: Vec<_> = imgs.iter().filter(|a| asset_size(a).is_none()).collect();
    let mut large: Vec<_> = imgs
        .iter()
        .filter(|a| asset_size(a).is_some_and(|n| n > 102400))
        .collect();
    large.sort_by_key(|a| std::cmp::Reverse(asset_size(a).unwrap_or(0)));
    let list = |xs: &Vec<&&Value>, size: bool| {
        let v = xs
            .iter()
            .take(5)
            .map(|a| {
                if size {
                    format!(
                        "{} ({}KB)",
                        a["url"].as_str().unwrap_or(""),
                        (asset_size(a).unwrap_or(0) as f64 / 1024.).round()
                    )
                } else {
                    a["url"].as_str().unwrap_or("").to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        if xs.len() > 5 {
            format!("{v}, and {} more", xs.len() - 5)
        } else {
            v
        }
    };
    let mut d = json!({"imageCount":imgs.len(),"legacyCount":legacy.len(),"oversizedCount":large.len(),"unsizedCount":unknown.len(),"thresholds":{"oversizedBytes":102400,"maxListed":5}});
    r.push(if imgs.is_empty() {
        pass("perf-image-encoding", "No images observed during render", d)
    } else if !legacy.is_empty() {
        d["legacy"] = json!(legacy.iter().map(|a| &a["url"]).collect::<Vec<_>>());
        d["oversized"] = json!(large.iter().map(|a| &a["url"]).collect::<Vec<_>>());
        let note = if large.is_empty() {
            String::new()
        } else {
            format!(
                "; {} image(s) also exceed 100KB: {}",
                large.len(),
                list(&large, true)
            )
        };
        fail(
            "perf-image-encoding",
            format!(
                "{} image(s) use legacy formats (BMP/TIFF) — replace with WebP or AVIF: {}{note}",
                legacy.len(),
                list(&legacy, false)
            ),
            d,
        )
    } else if !large.is_empty() {
        d["oversized"] = json!(large.iter().map(|a| &a["url"]).collect::<Vec<_>>());
        warn(
            "perf-image-encoding",
            format!(
                "{} image(s) transferred over 100KB: {}",
                large.len(),
                list(&large, true)
            ),
            d,
        )
    } else if !unknown.is_empty() {
        d["unsized"] = json!(unknown.iter().map(|a| &a["url"]).collect::<Vec<_>>());
        not_measured(
            "perf-image-encoding",
            format!(
                "No legacy image formats found, but transfer size could not be confirmed — {}",
                unsized_reason(unknown.len(), "image")
            ),
            d,
            "could-not-verify",
        )
    } else {
        pass(
            "perf-image-encoding",
            format!(
                "All {} image(s) are reasonably sized and use efficient formats",
                imgs.len()
            ),
            d,
        )
    });
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ctx(html: &str) -> Context {
        Context::from_html("http://127.0.0.1:1/", html)
    }
    fn result(rows: &[Value], id: &str) -> Value {
        rows.iter()
            .find(|v| v["ruleId"] == id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .clone()
    }

    #[test]
    fn cookie_purpose_needs_more_than_a_name() {
        let mut context = Context::from_html("https://example.test/", "<title>Guide</title>");
        context.cookies = Some(vec![
            json!({"name":"XSRF-TOKEN","httpOnly":false,"sameSite":"Lax","secure":true}),
            json!({"name":"auth_session","httpOnly":false,"sameSite":"Lax","secure":true}),
        ]);
        let rows = security_cookies(&context);
        let flags = result(&rows, "security-cookie-flags");
        assert_eq!(flags["reason"], "could-not-verify");
        assert_eq!(
            flags["details"]["missingHttpOnly"],
            json!(["XSRF-TOKEN", "auth_session"])
        );
        context.cookies.as_mut().unwrap()[0]["secure"] = json!(false);
        context.cookies.as_mut().unwrap()[0]["sameSite"] = json!("None");
        let flags = result(&security_cookies(&context), "security-cookie-flags");
        assert_eq!(flags["status"], "fail");
        assert_eq!(
            flags["details"]["invalidSameSiteNone"],
            json!(["XSRF-TOKEN"])
        );
    }

    #[test]
    fn cookie_dates_use_utc_and_the_full_cookie_year_range() {
        assert_eq!(
            cookie_expiry_ms("Fri, 31 Dec 9999 23:59:59 GMT"),
            Some(253402300799000)
        );
        assert_eq!(cookie_expiry_ms("01-Jan-70 0:0:0 GMT"), Some(0));
        assert_eq!(
            cookie_expiry_ms("Jan 1 00:00:00 69"),
            cookie_expiry_ms("01 Jan 2069 00:00:00 GMT")
        );
        for bad in [
            "31 Feb 2024 00:00:00",
            "01 Jan 1600 00:00:00",
            "01 Jan 2026 23:59:60",
            "unknown",
        ] {
            assert_eq!(cookie_expiry_ms(bad), None, "{bad}");
        }
    }

    #[test]
    fn cookie_lifetime_separates_session_invalid_and_far_future_expiry() {
        let mut c = ctx("<title>Guide</title>");
        c.now = Some(1_704_067_200_000);
        c.cookies = Some(vec![
            json!({"name":"session"}),
            json!({"name":"invalid","expires":"bad"}),
            json!({"name":"overridden","expires":"Fri, 31 Dec 9999 23:59:59 GMT","maxAge":60}),
        ]);
        let row = result(&security_cookies(&c), "security-cookie-lifetime");
        assert_eq!(row["status"], "not-measured");
        assert_eq!(row["details"]["sessionCookieCount"], 1);
        assert_eq!(row["details"]["invalidExpires"], json!(["invalid"]));
        c.cookies
            .as_mut()
            .unwrap()
            .push(json!({"name":"prefs","expires":"Fri, 31 Dec 9999 23:59:59 GMT"}));
        let row = result(&security_cookies(&c), "security-cookie-lifetime");
        assert_eq!(row["status"], "warn");
        assert_eq!(row["details"]["excessiveLifetime"][0]["name"], "prefs");
        assert_eq!(row["details"]["sessionCookieCount"], 1);
    }

    #[test]
    fn cookie_expiry_uses_the_captured_audit_time() {
        let mut context = ctx("<title>Guide</title>");
        context.now = Some(1_704_067_200_000);
        context.cookies = Some(vec![
            json!({"name":"prefs","expires":"Sun, 01 Jun 2025 00:00:00 GMT","sameSite":"Lax"}),
            json!({"name":"other","expires":"Sun, 01 Jun 2025 00:00:00 GMT","maxAge":60}),
        ]);
        let lifetime = result(&security_cookies(&context), "security-cookie-lifetime");
        assert_eq!(lifetime["status"], "warn");
        assert_eq!(
            lifetime["details"]["excessiveLifetime"],
            json!([{"name":"prefs","days":517.0}])
        );
    }

    #[test]
    fn absent_metrics_are_unmeasured_not_penalties() {
        let c = ctx("<p>Fixture</p>");
        let rows = vitals(&c);
        assert_eq!(rows.len(), 5);
        for r in rows {
            assert_eq!(r["status"], "not-measured");
            assert_eq!(r["weight"], 0);
        }
    }
    #[test]
    fn cwv_good_thresholds_are_inclusive_and_synthetic_inp_is_unscored() {
        let mut c = ctx("<p>Fixture</p>");
        c.cwv =
            Some(json!({"lcp":2500,"cls":0.1,"fcp":900,"ttfb":300,"inp":8,"inpSynthetic":true}));
        let rows = vitals(&c);
        assert_eq!(result(&rows, "cwv-lcp")["status"], "pass");
        assert_eq!(result(&rows, "cwv-cls")["status"], "pass");
        assert_eq!(result(&rows, "cwv-fcp")["status"], "pass");
        assert_eq!(result(&rows, "cwv-inp")["weight"], 0);
        assert_eq!(result(&rows, "cwv-inp")["details"]["synthetic"], true);
        c.cwv = Some(json!({"lcp":9000,"inp":8}));
        let rows = vitals(&c);
        assert_eq!(result(&rows, "cwv-lcp")["status"], "fail");
        assert_eq!(result(&rows, "cwv-inp")["status"], "pass");
    }
    #[test]
    fn no_images_are_real_vacuous_passes() {
        let rows = images(&ctx("<p>No media</p>"));
        assert_eq!(rows.len(), 15);
        assert_eq!(
            result(&rows, "images-alt-present"),
            json!({"ruleId":"images-alt-present","status":"pass","message":"No images found on page","score":100,"details":{"imageCount":0}})
        );
        assert_eq!(
            result(&rows, "images-oversized-delivery")["status"],
            "not-measured"
        );
    }
    #[test]
    fn alt_missing_empty_generic_and_excessive_stay_distinct() {
        let c = ctx(&format!(
            "<html lang=en><img src='photo.jpg'><img src='decorative.svg' alt=''><img src='hero.jpg' alt='photo'><img src='long.webp' alt='{}'>",
            "a".repeat(251)
        ));
        let rows = images(&c);
        assert_eq!(
            result(&rows, "images-alt-present")["details"]["missingCount"],
            1
        );
        assert_eq!(
            result(&rows, "images-alt-quality")["details"]["issueCount"],
            2
        );
        assert_eq!(result(&rows, "images-alt-length")["status"], "fail");
        assert_eq!(
            result(&rows, "images-alt-length")["details"]["excessiveCount"],
            1
        );
    }
    #[test]
    fn inline_minification_excludes_json_ld() {
        let c = ctx("<script type='application/ld+json'>{\"name\":\"schema\"}</script>");
        let r = minify(&c, true);
        assert_eq!(r["message"], "No inline JavaScript found");
        assert_eq!(r["details"]["scriptTagCount"], 0);
        let c = ctx(&format!(
            "<script>/* {} */var n=1;</script>",
            "comment ".repeat(80)
        ));
        let r = minify(&c, true);
        assert_eq!(r["status"], "warn");
        assert!(r["details"]["blockCommentBytes"].as_u64().unwrap() > 0);
    }
    #[test]
    fn asset_size_uses_complete_identity_bodies_without_a_length_header() {
        let mut c = ctx("<p>Fixture</p>");
        let mut script =
            json!({"resourceType":"script","statusCode":200,"headers":{},"bodyBytes":2049});
        c.assets = Some(vec![script.clone()]);
        assert_eq!(
            result(&asset_rules(&c), "perf-asset-compression")["status"],
            "warn"
        );
        script["bodyBytes"] = json!(2048);
        c.assets = Some(vec![script.clone()]);
        assert_eq!(
            result(&asset_rules(&c), "perf-asset-compression")["status"],
            "pass"
        );
        script["statusCode"] = json!(206);
        assert_eq!(asset_size(&script), None);
        script["statusCode"] = json!(200);
        script["headers"]["content-encoding"] = json!("br");
        assert_eq!(asset_size(&script), None);
        script["headers"]["content-length"] = json!("512");
        assert_eq!(asset_size(&script), Some(512));
    }
    #[test]
    fn assets_missing_length_are_not_read_as_small() {
        let mut c = ctx("<p>Fixture</p>");
        c.assets = Some(vec![
            json!({"url":"https://example.com/app.js","resourceType":"script","statusCode":200,"headers":{"content-type":"text/javascript"}}),
        ]);
        let rows = asset_rules(&c);
        assert_eq!(
            result(&rows, "perf-asset-compression")["status"],
            "not-measured"
        );
        assert_eq!(minify(&c, true)["status"], "not-measured");
        c.assets.as_mut().unwrap()[0]["headers"]["content-encoding"] = json!("gzip");
        assert_eq!(
            result(&asset_rules(&c), "perf-asset-compression")["status"],
            "pass"
        );
    }
    #[test]
    fn legacy_image_fails_even_when_size_unknown() {
        let mut c = ctx("<p>Fixture</p>");
        c.assets = Some(vec![
            json!({"url":"https://example.com/image.bmp","resourceType":"image","statusCode":200,"headers":{"content-type":"image/bmp"}}),
        ]);
        assert_eq!(
            result(&asset_rules(&c), "perf-image-encoding")["status"],
            "fail"
        );
    }
    #[test]
    fn csp_nonce_and_default_fallback_follow_reference() {
        let mut c = ctx("<p>Fixture</p>");
        c.headers.insert(
            "content-security-policy".into(),
            "script-src 'self' 'unsafe-inline'".into(),
        );
        assert_eq!(result(&security(&c), "security-csp-xss")["status"], "fail");
        c.headers.insert(
            "content-security-policy".into(),
            "script-src 'self' 'unsafe-inline' 'nonce-abc123'; object-src 'none'; base-uri 'none'"
                .into(),
        );
        assert_eq!(result(&security(&c), "security-csp-xss")["status"], "pass");
        c.headers.insert(
            "content-security-policy".into(),
            "default-src 'self'; frame-ancestors 'none'".into(),
        );
        assert_eq!(result(&security(&c), "security-csp")["status"], "pass");
    }
    #[test]
    fn security_uses_the_scheme_of_the_delivered_document() {
        let mut page = Context::from_html(
            "http://example.com/",
            "<form action='/contact'></form><script src='http://example.com/app.js'></script>",
        );
        page.redirect_chain = vec![
            json!({"url":"http://example.com/","statusCode":301}),
            json!({"url":"https://example.com/","statusCode":200}),
        ];
        page.headers.insert(
            "strict-transport-security".into(),
            "max-age=31536000".into(),
        );

        let rows = security(&page);
        assert_eq!(result(&rows, "security-https")["status"], "pass");
        assert_eq!(
            result(&rows, "security-https")["details"]["protocol"],
            "https:"
        );
        assert_eq!(result(&rows, "security-hsts")["status"], "pass");
        assert_eq!(result(&rows, "security-form-https")["status"], "pass");
        assert_eq!(result(&rows, "security-mixed-content")["status"], "fail");

        page.cookies = Some(vec![json!({"name":"preferences","sameSite":"Lax"})]);
        assert_eq!(security_cookies(&page)[0]["status"], "warn");
    }
    #[test]
    fn paste_observation_is_allowed_but_cancellation_fails() {
        let c = ctx(
            "<input onpaste='log(event)'><input type='password' onpaste='event.preventDefault()'>",
        );
        let r = result(&security(&c), "security-paste-blocking");
        assert_eq!(r["status"], "fail");
        assert_eq!(r["details"]["blocked"].as_array().unwrap().len(), 1);
        assert!(
            r["message"]
                .as_str()
                .unwrap()
                .contains("including 1 password field")
        );
    }
    #[test]
    fn missing_cookies_differ_from_no_cookies() {
        let mut c = ctx("<p>Fixture</p>");
        c.cookies = None;
        assert_eq!(security_cookies(&c)[0]["status"], "not-measured");
        c.cookies = Some(vec![]);
        assert_eq!(security_cookies(&c)[0]["status"], "pass");
        c.cookies = Some(vec![json!({"name":"sid","secure":false,"httpOnly":false})]);
        let flags = result(&security_cookies(&c), "security-cookie-flags");
        assert_eq!(flags["status"], "warn");
        assert_eq!(flags["details"]["missingSameSite"], json!(["sid"]));
        assert_eq!(flags["details"]["missingHttpOnly"], json!(["sid"]));
        assert_eq!(
            flags["details"]["sessionCookieIdentification"],
            "name-heuristic"
        );
        c.cookies = Some(vec![
            json!({"name":"analytics","secure":false,"httpOnly":false,"sameSite":"Lax","maxAge":401*86400}),
        ]);
        assert_eq!(security_cookies(&c)[0]["status"], "pass");
        assert_eq!(security_cookies(&c)[1]["status"], "warn");
    }
    #[test]
    fn single_page_inbound_rules_need_a_crawl() {
        for row in inbound(&ctx("<a href='/about'>About</a>")) {
            assert_eq!(row["status"], "not-measured");
            assert_eq!(row["reason"], "needs-crawl");
        }
    }
    #[test]
    fn inbound_graph_counts_clicks_not_url_depth() {
        let mut c = Context::from_html("http://127.0.0.1:1/deep/nested/page", "<p>Page</p>");
        c.site_pages = vec![
            json!({"url":"http://127.0.0.1:1/","html":"<html lang=en><main><a href='/deep/nested/page'>Detailed article</a></main>"}),
            json!({"url":c.url.as_str(),"html":c.html}),
        ].into();
        let rows = inbound(&c);
        assert_eq!(result(&rows, "links-depth")["details"]["depth"], 1);
        assert_eq!(result(&rows, "links-orphan-pages")["status"], "pass");
        assert_eq!(
            result(&rows, "links-orphan-pages")["details"]["singleReferrer"],
            true
        );
        assert_eq!(result(&rows, "links-chrome-inbound")["status"], "pass");
        assert_eq!(result(&rows, "links-inbound-anchor-text")["status"], "pass");
    }
    #[test]
    fn observed_rendered_edges_measure_clicks_but_sitemap_seed_depth_does_not() {
        let entry = "https://example.com/";
        let rendered = "https://example.com/rendered";
        let sitemap = "https://example.com/sitemap-page";
        let mut c = Context::from_html(rendered, "<p>Page</p>");
        c.site_pages = vec![
            json!({"url":entry,"html":"<title>Client shell</title>","sitemapDiscovery":true,
                "crawlLinks":[{"href":rendered,"text":"Detailed article","isNoFollow":false,"inChrome":false}]}),
            json!({"url":rendered,"html":c.html,"depth":0}),
            json!({"url":sitemap,"html":"<p>Sitemap only</p>","depth":0}),
        ].into();
        let rows = inbound(&c);
        assert_eq!(result(&rows, "links-depth")["details"]["depth"], 1);
        assert_eq!(
            result(&rows, "links-orphan-pages")["details"]["inboundLinkCount"],
            1
        );
        let anchor = result(&rows, "links-inbound-anchor-text");
        assert_eq!(anchor["status"], "not-measured");
        assert_eq!(anchor["reason"], "could-not-verify");
        assert_eq!(anchor["details"]["followedInboundCount"], 1);
        assert_eq!(anchor["details"]["genericAnchorCount"], 0);
        c.url = Url::parse(sitemap).unwrap();
        assert_eq!(
            result(&inbound(&c), "links-depth")["status"],
            "not-measured"
        );
    }

    #[test]
    fn observed_distance_uses_final_document_base_and_preserves_distinct_seeds() {
        let entry = "https://example.test/";
        let alias = "https://example.test/moved";
        let document = "https://example.test/guide/start";
        let target = "https://example.test/kb/target";
        let seed = "https://example.test/sitemap-only?ignored=1";
        let mut c = Context::from_html(target, "<p>Target</p>");
        c.site_pages = vec![
            json!({"url":entry,"html":"<a href='/moved'>Guide</a>"}),
            json!({"url":alias,"html":"<base href='../kb/'><a href='target#faq'>Help</a>","depth":8,
                "redirectChain":[{"url":alias,"status":302},{"url":document,"status":200}]}),
            json!({"url":target,"html":c.html,"depth":99}),
            json!({"url":seed,"depth":0,"html":"<link rel='canonical' href='/'>"}),
        ]
        .into();
        let graph = InboundGraph::new(&c);
        assert_eq!(graph.distance_for(entry), Some(0));
        assert_eq!(graph.distance_for(alias), Some(1));
        assert_eq!(graph.distance_for(document), Some(1));
        assert_eq!(graph.distance_for(target), Some(2));
        assert_eq!(graph.distance_for(seed), None);
        assert_eq!(result(&inbound(&c), "links-depth")["details"]["depth"], 2);

        Arc::make_mut(&mut c.site_pages)[0]["linkedGraphEntry"] = Value::Null;
        assert_eq!(InboundGraph::new(&c).distance_for(target), None);
    }

    #[test]
    fn a_link_to_an_alias_keeps_evidence_even_when_it_redirects_back() {
        let entry = "https://example.test/";
        let redirect = "https://example.test/alias";
        let mut c = Context::from_html(redirect, "<p>Body</p>");
        c.site_pages = vec![
            json!({"url":entry,"html":"<a href='/alias'>An example</a>"}),
            json!({"url":redirect,"html":"<a href='/alias'>An example</a>",
                "redirectChain":[{"url":redirect,"status":302},{"url":entry,"status":200}]}),
        ]
        .into();
        let findings = inbound(&c);
        assert_eq!(result(&findings, "links-depth")["details"]["depth"], 1);
        let inbound_links = result(&findings, "links-orphan-pages");
        assert_eq!(inbound_links["status"], "not-measured");
        assert_eq!(inbound_links["reason"], "not-applicable");
        assert_eq!(inbound_links["details"]["linkedFrom"], json!([entry]));
    }

    #[test]
    fn unlinked_redirect_source_is_not_an_orphan() {
        let entry = "https://example.test/";
        let alias = "https://example.test/old";
        let mut c = Context::from_html(alias, "<p>Destination document</p>");
        c.site_pages = vec![
            json!({"url":entry,"html":"<p>Home</p>"}),
            json!({"url":alias,"html":c.html,"statusCode":200,"redirectChain":[
                {"url":alias,"statusCode":301},{"url":"https://example.test/new","statusCode":200}
            ]}),
        ]
        .into();
        let findings = inbound(&c);
        let orphan = result(&findings, "links-orphan-pages");
        assert_eq!(orphan["status"], "not-measured");
        assert_eq!(orphan["reason"], "not-applicable");
        assert_eq!(orphan["details"]["inboundLinkCount"], 0);
        assert!(orphan["details"]["recommendation"].is_null());
    }

    #[test]
    fn explicitly_nonindexable_unlinked_page_preserves_observed_link_count() {
        let entry = "https://example.test/";
        let seed = "https://example.test/private-preview";
        let mut c = Context::from_html(seed, "<meta name='robots' content='noindex'>");
        c.site_pages = vec![
            json!({"url":entry,"html":"<p>Home</p>"}),
            json!({"url":seed,"html":c.html,"depth":0}),
        ]
        .into();
        let findings = inbound(&c);
        let candidate = result(&findings, "links-orphan-pages");
        assert_eq!(candidate["status"], "not-measured");
        assert_eq!(candidate["reason"], "not-applicable");
        assert_eq!(candidate["details"]["inboundLinkCount"], 0);
    }

    #[test]
    fn staging_labels_are_advisory_only_on_production_pages() {
        let c = Context::from_html(
            "https://example.org/",
            "<a href='https://example.dev/'>Docs</a><a href='https://stage.example.org/path'>Preview</a>",
        );
        let check = |staging| {
            links(&c, staging)
                .into_iter()
                .find(|r| r["ruleId"] == "links-external-count")
                .unwrap()
        };
        let row = check(false);
        assert_eq!(row["advisory"], true);
        let suspects = &row["details"]["possibleStagingLinks"];
        assert_eq!(suspects.as_array().unwrap().len(), 1);
        assert_eq!(suspects[0]["anchor"], "Preview");
        assert!(check(true)["details"]["possibleStagingLinks"].is_null());
    }

    #[test]
    fn exposed_credentials_are_matched_once_with_masked_match() {
        let c = ctx("<script>var key='AKIA0123456789ABCDEF';</script>");
        let r = secrets(&c);
        assert_eq!(r["status"], "fail");
        assert_eq!(r["details"]["totalSecrets"], 1);
        assert_eq!(r["details"]["secrets"][0]["match"], "AKIA0123...CDEF");
    }
}

fn oversized_delivery(c: &Context) -> Value {
    let id = "images-oversized-delivery";
    let Some(entries) = c.probes.as_ref().and_then(|v| v["imageSizing"].as_array()) else {
        return not_measured(
            id,
            "The render did not report image sizes",
            Value::Null,
            "probe-failed",
        );
    };
    if entries.is_empty() {
        return not_measured(
            id,
            "No displayed images on this page",
            Value::Null,
            "not-applicable",
        );
    }
    let area = |v: &Value| v["width"].as_f64().unwrap_or(0.) * v["height"].as_f64().unwrap_or(0.);
    let mut byurl: Vec<(&str, &Value)> = vec![];
    for entry in entries {
        let src = entry["src"].as_str().unwrap_or("");
        if let Some((_, known)) = byurl.iter_mut().find(|(u, _)| *u == src) {
            if area(entry) > area(known) {
                *known = entry;
            }
        } else {
            byurl.push((src, entry));
        }
    }
    let mut unknown = 0;
    let mut oversized = vec![];
    for (src, e) in &byurl {
        let natural =
            e["naturalWidth"].as_f64().unwrap_or(0.) * e["naturalHeight"].as_f64().unwrap_or(0.);
        let needed = area(e) * 4.;
        if natural <= needed {
            continue;
        }
        let measured = c
            .assets
            .as_ref()
            .and_then(|assets| assets.iter().find(|a| a["url"] == *src))
            .and_then(|a| a["headers"]["content-length"].as_str())
            .filter(|s| re(r"^\d+$", s.trim()))
            .and_then(|s| s.trim().parse::<u64>().ok())
            .or_else(|| {
                if c.rule_enabled("images-oversized-delivery") && re("(?i)^https?:", src) {
                    c.fetch_status(src)
                        .ok()
                        .and_then(|p| p.headers.get("content-length").and_then(|s| s.parse().ok()))
                } else {
                    None
                }
            });
        let Some(bytes) = measured else {
            unknown += 1;
            continue;
        };
        let waste = (bytes as f64 * (1. - needed / natural)).round() as u64;
        if waste > 4096 {
            oversized.push(json!({"url":src,"natural":format!("{}×{}",e["naturalWidth"],e["naturalHeight"]),"displayed":format!("{}×{}",e["width"],e["height"]),"bytes":bytes,"wasteBytes":waste}));
        }
    }
    oversized.sort_by_key(|v| std::cmp::Reverse(v["wasteBytes"].as_u64().unwrap_or(0)));
    let total: u64 = oversized
        .iter()
        .map(|v| v["wasteBytes"].as_u64().unwrap_or(0))
        .sum();
    let mut d = json!({"imagesChecked":byurl.len()});
    if unknown > 0 {
        d["sizeUnknown"] = json!(unknown)
    }
    if !oversized.is_empty() {
        d["oversizedCount"] = json!(oversized.len());
        d["totalWasteBytes"] = json!(total);
        d["oversized"] = json!(oversized.iter().take(10).collect::<Vec<_>>());
    }
    if oversized.is_empty() {
        pass(
            id,
            format!(
                "{} image(s) are served at about the size they are shown",
                byurl.len()
            ),
            d,
        )
    } else {
        d["recommendation"] = json!(
            "Serve each image at most twice its displayed size, with srcset for the sizes the layout uses."
        );
        emit(
            id,
            if total > 204800 { "fail" } else { "warn" },
            format!(
                "{} image(s) are larger than they are shown, wasting about {} KiB",
                oversized.len(),
                (total as f64 / 1024.).round()
            ),
            d,
        )
    }
}
fn unused_code(c: &Context, kind: &str) -> Value {
    let id = if kind == "js" {
        "perf-unused-js"
    } else {
        "perf-unused-css"
    };
    let label = if kind == "js" { "JavaScript" } else { "CSS" };
    let Some(coverage) = c.coverage.as_ref() else {
        return not_measured(
            id,
            "The browser code coverage probe did not return results",
            Value::Null,
            "probe-failed",
        );
    };
    let resources = coverage[kind].as_array().cloned().unwrap_or_default();
    if resources.is_empty() {
        return not_measured(
            id,
            format!("No {label} files loaded"),
            Value::Null,
            "not-applicable",
        );
    }
    let mut ranked = resources.clone();
    ranked.sort_by_key(|v| std::cmp::Reverse(v["unusedBytes"].as_u64().unwrap_or(0)));
    let total: u64 = ranked
        .iter()
        .map(|v| v["unusedBytes"].as_u64().unwrap_or(0))
        .sum();
    let wasteful = ranked
        .iter()
        .filter(|v| v["unusedBytes"].as_u64().unwrap_or(0) >= 20480)
        .count();
    let mut d = json!({"files":resources.len(),"unusedBytes":total,"top":ranked.iter().take(10).map(|v|{let url=v["url"].as_str().unwrap_or("");let base=c.url.host_str().unwrap_or("").trim_start_matches("www.");let first=Url::parse(url).ok().and_then(|u|u.host_str().map(str::to_string)).is_some_and(|h|h==base||h.ends_with(&format!(".{base}")));let t=v["totalBytes"].as_f64().unwrap_or(0.);let unused=v["unusedBytes"].as_f64().unwrap_or(0.);json!({"url":url,"party":if first{"first-party"}else{"third-party"},"totalBytes":v["totalBytes"],"unusedBytes":v["unusedBytes"],"unusedPercent":if t>0.{(unused/t*100.).round()}else{0.}})}).collect::<Vec<_>>()});
    if total >= 256000 || wasteful > 0 {
        d["recommendation"] = json!(if kind == "js" {
            "Split bundles by route and load code when it is needed; drop libraries the page does not use."
        } else {
            "Remove unused selectors, split CSS by page, and inline only what the first screen needs."
        });
    }
    if total >= 256000 {
        fail(
            id,
            format!(
                "{} KiB of {label} loaded but never run during page load",
                (total as f64 / 1024.).round()
            ),
            d,
        )
    } else if wasteful > 0 {
        warn(
            id,
            format!(
                "{wasteful} {label} file(s) are mostly unused during load ({} KiB in total)",
                (total as f64 / 1024.).round()
            ),
            d,
        )
    } else {
        pass(
            id,
            format!(
                "{label} loaded is mostly used ({} KiB unused)",
                (total as f64 / 1024.).round()
            ),
            d,
        )
    }
}

#[cfg(test)]
#[test]
fn fragment_targets_follow_the_base_redirect_and_rendered_dom_in_any_order() -> anyhow::Result<()> {
    for order in [[0, 1], [1, 0]] {
        let mut from = Context::from_html(
            "https://example.test/start",
            r#"
          <base href="/docs/">
          <a href="old#gone">Missing</a><a href="old#present">Present</a>
          <a href="old#%D8%A2">Unicode</a><a href="new#named">Named</a>
          <a href="old#TOP">Top</a><a href="old#">Empty</a>
          <a href="old#:~:text=New">Text</a><a href="old#present:~:text=New">Section</a>
          <a href="https://user:secret@example.test/docs/old#private">Private</a>
          <a href="https://elsewhere.test/#away">External</a>"#,
        );
        let mut to = Context::from_html("https://example.test/docs/old", "<p id=gone>Old</p>");
        to.redirect_chain = vec![json!({"url":"https://example.test/docs/new","statusCode":200})];
        to.rendered_html =
            Some("<p id=present>New</p><p id=آ>Persian</p><a name=named></a>".into());
        let mut site = crate::peers::Peers::new()?;
        for (i, index) in order.into_iter().enumerate() {
            site.stage_fragments(i, [&from, &to][index])?;
        }
        from.peers = Some(Arc::new(site));
        let result = fragment_links(&from);
        assert_eq!(result["status"], "warn", "{result}");
        let d = &result["details"];
        assert_eq!(d["fragmentLinksChecked"], 6);
        assert!(d.get("uncheckedCount").is_none());
        assert!(!d.to_string().contains("secret"));
        assert_eq!(d["brokenCount"], 1);
        assert_eq!(d["brokenLinks"][0]["originalHref"], "old#gone");
        assert_eq!(
            d["brokenLinks"][0]["destination"],
            "https://example.test/docs/new"
        );
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn fragment_redirect_overrides_apply_only_to_the_requested_alias() -> anyhow::Result<()> {
    let mut from = Context::from_html(
        "https://example.test/",
        "<a href='/old#gone'>Redirect</a><a href='/new#gone'>Direct</a>",
    );
    for (location, checked) in [("/middle#shipping", 2), ("/middle#", 1)] {
        let mut to = Context::from_html("https://example.test/old", "<p id=shipping>Shipping</p>");
        to.redirect_chain = vec![
            json!({"url":"https://example.test/old","statusCode":301,"location":"/first#gone"}),
            json!({"url":"https://example.test/first","statusCode":301,"location":location}),
            json!({"url":"https://example.test/middle","statusCode":301,"location":"/new"}),
            json!({"url":"https://example.test/new","statusCode":200}),
        ];
        let mut site = crate::peers::Peers::new()?;
        site.stage_fragments(0, &to)?;
        from.peers = Some(Arc::new(site));
        let result = fragment_links(&from);
        let d = &result["details"];
        assert_eq!(d["fragmentLinksChecked"], checked);
        assert_eq!(d["brokenCount"], 1);
        assert_eq!(d["brokenLinks"][0]["originalHref"], "/new#gone");
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn fragment_links_exclude_redirects_with_credentials() -> anyhow::Result<()> {
    let mut from = Context::from_html("https://example.test/", "<a href='/old#test'>Old</a>");
    let mut to = Context::from_html("https://example.test/old", "<p>Public</p>");
    to.redirect_chain =
        vec![json!({"url":"https://user:secret@example.test/new","statusCode":200})];
    let mut site = crate::peers::Peers::new()?;
    site.stage_fragments(0, &to)?;
    from.peers = Some(Arc::new(site));
    let result = fragment_links(&from);
    assert_eq!(result["status"], "not-measured");
    assert!(!result.to_string().contains("secret"));
    Ok(())
}

#[cfg(test)]
#[test]
fn group3_reference_oracle_parity() {
    let cases: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/group3-oracle.json")).unwrap();
    let mut mismatches = vec![];
    for case in cases.as_array().unwrap() {
        let spec = &case["spec"];
        let mut c = Context::from_html(
            spec["url"].as_str().unwrap(),
            spec["html"].as_str().unwrap(),
        );
        c.headers = spec["headers"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().into()))
            .collect();
        c.links.clear();
        c.images = spec["images"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| crate::context::ImageInfo {
                src: v["src"].as_str().unwrap().into(),
                alt: v["alt"].as_str().unwrap_or("").into(),
                has_alt: v["hasAlt"] == true,
                width: v["width"].as_str().map(str::to_string),
                height: v["height"].as_str().map(str::to_string),
                is_lazy_loaded: v["isLazyLoaded"] == true,
            })
            .collect();
        c.cookies = spec["cookies"].as_array().cloned();
        c.assets = spec["assets"].as_array().cloned();
        c.probes = spec.get("probes").cloned();
        c.coverage = spec.get("coverage").cloned();
        c.cwv = spec.get("cwv").cloned();
        let rows = run(&c);
        let captured = case["results"].as_array().unwrap();
        let model_10 = &case["model10Expected"];
        if let Some(overrides) = model_10.as_object() {
            for (id, expected) in overrides {
                assert_eq!(expected["ruleId"], id.as_str());
                assert!(captured.iter().any(|row| row["ruleId"] == id.as_str()));
            }
        }
        for reference in captured {
            let id = reference["ruleId"].as_str().unwrap();
            let expected = model_10.get(id).unwrap_or(reference);
            let actual = rows.iter().find(|v| v["ruleId"] == id).unwrap();
            if actual != expected {
                mismatches.push(format!(
                    "{} / {}\nexpected: {}\nactual: {}",
                    spec["name"], id, expected, actual
                ));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} reference differences:\n{}",
        mismatches.len(),
        mismatches.join("\n\n")
    );
}

#[cfg(test)]
#[test]
fn rendered_image_waste_uses_two_times_display_density() {
    let mut c = Context::from_html("http://127.0.0.1:1/", "<img src='hero.webp'>");
    c.probes = Some(
        json!({"imageSizing":[{"src":"https://example.com/hero.webp","naturalWidth":1000,"naturalHeight":1000,"width":250,"height":250}]}),
    );
    c.assets = Some(vec![
        json!({"url":"https://example.com/hero.webp","headers":{"content-length":"512000"}}),
    ]);
    let r = oversized_delivery(&c);
    assert_eq!(r["status"], "fail");
    assert_eq!(r["details"]["totalWasteBytes"], 384000);
    assert_eq!(r["details"]["oversized"][0]["natural"], "1000×1000");
    c.probes.as_mut().unwrap()["imageSizing"][0]["width"] = json!(500);
    c.probes.as_mut().unwrap()["imageSizing"][0]["height"] = json!(500);
    assert_eq!(oversized_delivery(&c)["status"], "pass");
}
#[cfg(test)]
#[test]
fn unused_code_reports_first_and_third_party_with_exact_thresholds() {
    let mut c = Context::from_html("https://www.example.com/", "<p>Fixture</p>");
    c.coverage = Some(
        json!({"js":[{"url":"https://cdn.example.com/app.js","totalBytes":300000,"unusedBytes":256000}],"css":[]}),
    );
    let r = unused_code(&c, "js");
    assert_eq!(r["status"], "fail");
    assert_eq!(r["details"]["top"][0]["party"], "first-party");
    assert_eq!(unused_code(&c, "css")["reason"], "not-applicable");
    c.coverage.as_mut().unwrap()["js"][0]["url"] = json!("https://external.invalid/app.js");
    c.coverage.as_mut().unwrap()["js"][0]["unusedBytes"] = json!(20480);
    let r = unused_code(&c, "js");
    assert_eq!(r["status"], "warn");
    assert_eq!(r["details"]["top"][0]["party"], "third-party");
}
