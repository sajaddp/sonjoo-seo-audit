import { t } from './locale.js';
import { download, markupEditor, snippet, targetEditor, crux } from './tools.js';
import { replayButton } from './replay.js';
import { api, confirmDeletion, crawlReachability, el, icon, issueAction, issueAdvice, recordedCrawlDepth, safeAddress, siteArchitectureHref, table } from './core.js';
import { extractionEvidence } from './extraction-results.js';
import { fixValidationAction } from './validation.js';

const counts = new Intl.NumberFormat();
const decimals = new Intl.NumberFormat(undefined, { maximumFractionDigits: 3 });
const pageSize = 25;

const list = (value) => Array.isArray(value) ? value : [];
const count = (value) => Number.isFinite(value) ? counts.format(value) : null;
const time = (value) => Number.isFinite(value) ? `${decimals.format(value)} ms` : null;
const measurement = (value) => value === '' ? 'Missing' : value;

function missing(text = t('Unavailable')) {
  return el('span', { class: 'url-detail-unavailable' }, text);
}

function pairs(values, className = '') {
  return el('dl', { class: `url-detail-facts ${className}` }, values.map(([label, value]) =>
    el('div', {}, el('dt', {}, label), el('dd', { dir: className === 'url-detail-issue-counts' ? null : 'auto' }, value ?? missing()))));
}

function address(value, label) {
  if (!value) return null;
  const href = safeAddress(value);
  return href ? el('a', { class: 'investigation-address', href, target: '_blank', rel: 'noopener noreferrer' }, label ?? value)
    : el('span', { class: 'investigation-address' }, label ?? value);
}

function observedAddress(entry, field = 'url') {
  const value = entry?.[field];
  if (!value) return null;
  return entry.queryRedacted
    ? el('span', { class: 'url-detail-redacted' }, el('span', { class: 'investigation-address' }, value),
      el('small', { class: 'muted' }, 'Query withheld'))
    : address(value);
}

function disclosure(title, content, { open = false, size, className = '' } = {}) {
  const body = el('div', { class: 'investigation-disclosure-body url-detail-disclosure-body' });
  const panel = el('details', { open, class: `investigation-disclosure ${className}` },
    el('summary', {}, el('span', {}, title),
      size != null && el('span', { class: 'investigation-count' }, count(size)), icon('chevronDown', 15)), body);
  if (open) body.append(content());
  else panel.addEventListener('toggle', function mount() {
    if (!panel.open) return;
    body.append(content());
    panel.removeEventListener('toggle', mount);
  });
  return panel;
}

function observation(section) {
  if (Array.isArray(section)) return { state: 'measured', items: section, total: section.length };
  return section ?? { state: 'unavailable', items: [], total: 0 };
}

function sectionMessage(section, empty) {
  if (section.state === 'unavailable') return 'This evidence is unavailable in this report.';
  if (section.state === 'unmeasured') return 'This evidence was not measured for this URL.';
  return empty;
}

function pagedSection(initial, render, { label, empty, load, start = 0, limit = pageSize, initialOffset = start } = {}) {
  const content = el('div', { class: 'url-detail-page-content', tabindex: '-1' });
  const status = el('p', { class: 'url-detail-page-status', role: 'status' });
  const previous = el('button', { type: 'button', onclick: () => change(Math.max(start, offset - limit)) }, t('Previous'));
  const next = el('button', { type: 'button', onclick: () => change(offset + list(current.items).length) }, t('Next'));
  const navigation = el('nav', { class: 'url-detail-pagination', 'aria-label': `${label} pages`, hidden: true },
    previous, status, next);
  const failure = el('div', { class: 'row url-detail-page-failure', hidden: true });
  const errorMessage = el('p', { role: 'status' });
  const retry = el('button', { type: 'button' }, t('Retry'));
  failure.append(errorMessage, retry);
  const surface = el('div', { class: 'url-detail-paged-section' }, content, navigation, failure);
  let offset = initialOffset;
  let current = initial;
  let pending = false;

  function show() {
    const values = list(current.items);
    const total = current.total ?? values.length;
    const canPage = Boolean(load && current.state === 'measured' && total > 0);
    content.replaceChildren(values.length ? render(values) : el('p', { class: 'url-detail-note' }, sectionMessage(current, empty)));
    navigation.hidden = !canPage || (offset === start && offset + values.length >= total);
    previous.disabled = offset <= start;
    next.disabled = !values.length || offset + values.length >= total;
    status.textContent = total && values.length ? `${count(offset + 1)}–${count(offset + values.length)} of ${count(total)}` : '';
  }

  async function change(to) {
    if (pending || !load) return;
    pending = true;
    const focused = document.activeElement;
    navigation.setAttribute('aria-busy', 'true');
    status.textContent = t('Loading…');
    failure.hidden = true;
    try {
      const result = to === initialOffset ? initial : await load(to, limit);
      if (!surface.isConnected) return;
      current = observation(result);
      offset = to;
      show();
      if ((focused === next && next.disabled || focused === previous && previous.disabled || focused === retry)
          && (document.activeElement === focused || document.activeElement === document.body)) content.focus();
    } catch (error) {
      if (!surface.isConnected) return;
      const values = list(current.items);
      status.textContent = values.length ? `${count(offset + 1)}–${count(offset + values.length)} of ${count(current.total)}` : '';
      errorMessage.textContent = error.message || 'This part of the report could not be loaded.';
      retry.onclick = () => change(to);
      failure.hidden = false;
    } finally {
      pending = false;
      navigation.removeAttribute('aria-busy');
    }
  }

  show();
  return surface;
}

function recordedTable(data, columns, renderRow, label, empty) {
  const captured = list(data?.items);
  if (!data || data.state) {
    return el('p', { class: 'url-detail-note' }, sectionMessage(observation(data), empty));
  }
  const load = (offset, limit) => ({
    state: 'measured', total: captured.length, items: captured.slice(offset, offset + limit),
  });
  const view = pagedSection(load(0, pageSize), (values) => table(columns, values.map(renderRow), { label }), { label, empty, load });
  if (data.truncated) {
    view.append(el('p', { class: 'url-detail-note' },
      `This report retains ${count(captured.length)}${Number.isFinite(data.total) ? ` of ${data.totalIsLowerBound ? 'at least ' : ''}${count(data.total)}` : ''} recorded entries.`));
  }
  return view;
}

function affectedResources(details, url) {
  const urls = new Map();
  const fields = ['url', 'href', 'src', 'targetUrl', 'resourceUrl', 'imageUrl', 'scriptUrl', 'assetUrl'];
  const walk = (value, depth) => {
    if (urls.size >= 8 || !value || depth > 3 || typeof value !== 'object') return;
    if (Array.isArray(value)) {
      for (const item of value.slice(0, 12)) walk(item, depth + 1);
      return;
    }
    for (const field of fields) {
      const candidate = value[field];
      if (typeof candidate !== 'string' || !/^(?:https?:\/\/|\/)/i.test(candidate)) continue;
      try {
        const href = safeAddress(new URL(candidate, url).href);
        if (href && href !== url && urls.size < 8) urls.set(href, value.statusCode ?? value.status);
      } catch {
        // Keep malformed resource addresses in the recorded technical evidence.
      }
    }
    for (const part of Object.values(value).slice(0, 30)) walk(part, depth + 1);
  };
  walk(details, 0);
  return [...urls];
}

function renderIssue(issue, row, ruleHref, context) {
  const advisory = issue.advisory || issue.status === 'advisory';
  const failed = issue.status === 'fail';
  const outcome = advisory ? t('Advisory') : failed ? t('Failed') : issue.status === 'warn' ? t('Warning') : 'Finding';
  const destination = ruleHref?.(issue);
  const name = t(issueAction(issue) || issue.ruleName || issue.ruleId || 'Finding');
  const advice = t(issueAdvice(issue, issue.recommendation));
  const hasEvidence = issue.details && Object.keys(issue.details).some((key) => key !== 'pageUrl');
  const item = el('li', { class: 'url-detail-issue' },
    el('div', { class: 'url-detail-issue-head' }, el('h4', {}, name),
      el('span', { class: `pill ${advisory ? '' : failed ? 'danger' : 'warning'}` }, outcome)),
    issue.message && el('p', { dir: 'auto' }, issue.message),
    advice && el('p', { class: 'url-detail-recommendation' },
      el('strong', {}, t('Suggested fix')), ' ', el('bdi', {}, advice)));
  const resources = affectedResources(issue.details, row.finalUrl ?? row.url);
  if (resources.length) {
    item.append(el('div', { class: 'url-detail-issue-resources' },
      el('h5', {}, 'Affected resources'), el('ul', {}, resources.map(([href, status]) =>
        el('li', {}, address(href), Number.isInteger(status) && el('span', { class: 'muted' }, `HTTP ${status}`))))));
  }
  const actions = el('div', { class: 'url-detail-issue-actions' });
  const forIssue = (action) => t('{action} for {name}', { action, name });
  if (destination) {
    const label = t(destination.startsWith('#fix-') ? 'Open in prioritized fixes' : 'Open rule evidence');
    actions.append(el('a', { class: 'url-detail-inspect', href: destination, 'aria-label': forIssue(label) }, label));
  }
  if (!advisory && context?.base && issue.ruleId && (failed || issue.status === 'warn')) {
    const query = new URLSearchParams({ format: 'xlsx', ruleId: issue.ruleId });
    actions.append(el('a', { class: 'url-detail-inspect', href: `${context.base}/export?${query}`,
      'aria-label': forIssue(t('Download issue workbook')) }, t('Download issue workbook')));
  }
  if (actions.childElementCount) item.append(actions);
  if (context && !advisory) {
    const validate = fixValidationAction(context, { ruleId: issue.ruleId, url: row.url }, t('Validate fix'), forIssue(t('Validate fix')));
    if (validate) item.append(validate);
  }
  if (hasEvidence) item.append(disclosure(t('Technical evidence'), () => {
    const json = JSON.stringify(issue.details, null, 2);
    return el('pre', { class: 'url-detail-technical', tabindex: '0', 'aria-label': forIssue(t('Technical evidence')) },
      json.length > 20000 ? json.slice(0, 20000) + '\nFull evidence is available in the report JSON.' : json);
  }, { className: 'url-detail-issue-evidence' }));
  return item;
}

function findingsSection(section, { row, ruleHref, loadSection, context, selectedRule }) {
  const { counts: measured = {}, total, items = [] } = section;
  const title = el('h3', { id: 'crawl-url-findings-title', tabindex: '-1' }, t('SEO issues'));
  const root = el('section', { class: 'url-detail-section', 'aria-labelledby': title.id }, title);
  if (section.state !== 'measured') {
    root.append(el('p', { class: 'url-detail-note' }, sectionMessage(section)));
    return root;
  }
  const metrics = [
    [t('Failed'), measured.failed], [t('Warnings'), measured.warnings], [t('Advisory'), measured.advisory],
    [t('Passed'), measured.passed], [t('Not measured'), measured.unmeasured],
  ].filter(([, value]) => Number.isFinite(value));
  if (metrics.length) root.append(pairs(metrics.map(([label, value]) => [label, count(value)]), 'url-detail-issue-counts'));
  if (!items.length) {
    root.append(el('p', { class: 'url-detail-note' }, total ? 'Issue evidence is unavailable.' : t('No issues were recorded on this URL.')));
    return root;
  }
  const render = (values) => el('ul', { class: 'url-detail-issues' }, values.map((issue) => {
    const item = renderIssue(issue, row, ruleHref, context);
    if (selectedRule && issue.ruleId === selectedRule) item.dataset.selected = '';
    return item;
  }));
  if (selectedRule) {
    root.append(pagedSection(section, render, {
      label: t('SEO issues'), empty: t('No issues were recorded on this URL.'), initialOffset: section.offset,
      load: (offset, limit) => loadSection('findings', offset, limit),
    }));
    return root;
  }
  const previewSize = Math.min(3, items.length);
  root.append(render(items.slice(0, previewSize)));
  if (total > previewSize) {
    const initial = { ...section, items: items.slice(previewSize) };
    const load = loadSection && ((offset, limit) => loadSection('findings', offset, limit));
    root.append(disclosure(t('More issues'), () => pagedSection(initial, render, {
      label: 'More SEO issues', empty: 'No additional issue evidence was recorded.', load,
      start: previewSize, limit: initial.items.length || pageSize,
    }), { size: total - previewSize }));
  }
  return root;
}

function linkSection(kind, section, { urlHref, loadSection, distinctOutlinks }) {
  const incoming = kind === 'inlinks';
  const label = incoming ? t('Internal inlinks') : t('Internal outlinks');
  const column = incoming ? 'Source URL' : 'Target URL';
  const render = (values) => table([column, 'Anchor text', t('Type')], values.map((link) => {
    const value = incoming ? link.sourceUrl : link.targetUrl;
    const known = incoming ? link.sourceKnown : link.targetKnown;
    const inspect = known === true && value && urlHref?.(value);
    return [el('div', { class: 'url-detail-link-cell' }, address(value),
      inspect && el('a', { class: 'url-detail-inspect', href: inspect, dataset: { relatedUrl: value },
        'aria-label': t('Inspect URL') + ' ' + value }, t('Inspect URL'))),
    link.anchor || null, link.source === 'javascript' ? `${link.linkType} (JavaScript)` : link.linkType];
  }), { label });
  const load = loadSection && ((offset, limit) => loadSection(kind, offset, limit));
  return disclosure(label, () => el('div', {},
    !incoming && distinctOutlinks != null && section.total !== distinctOutlinks && el('p', { class: 'url-detail-note' },
      `Distinct internal destinations in the inventory: ${count(distinctOutlinks)}.`),
    pagedSection(section, render, { label, empty: 'No links were recorded.', load })),
  { size: section.state === 'measured' ? section.total : undefined, open: Boolean(section.items?.length) });
}

function responses(row, response) {
  const redirects = Array.isArray(response?.redirects) ? response.redirects : null;
  const headers = Array.isArray(response?.headers) ? response.headers : null;
  return el('div', { class: 'url-detail-subsections' },
    pairs([['Initial HTTP status', row.status], ['Final HTTP status', row.finalStatus], ['Content type', row.contentType],
      ['Response time', time(row.responseTimeMs)], ['Redirect hops', count(row.redirectCount)],
      ['robots.txt HTTP status', response?.robotsStatus]], 'url-detail-facts-bordered'),
    response?.redirectLoop && el('p', { class: 'investigation-notice investigation-problem' }, 'A redirect loop was recorded.'),
    el('section', { class: 'url-detail-subsection' }, el('h3', {}, 'Redirect chain'),
      redirects?.length ? table(['URL', t('HTTP status')], redirects.map((hop) => [observedAddress(hop), hop.status]), { label: 'Redirect chain' })
        : el('p', { class: 'url-detail-note' }, redirects || row.redirectCount === 0 ? 'No redirects were recorded.'
          : 'Redirect evidence is unavailable in this report.'),
      response?.redirectsTruncated && el('p', { class: 'url-detail-note' }, 'The stored redirect chain is partial.')),
    el('section', { class: 'url-detail-subsection' }, el('h3', {}, 'Response headers'),
      headers?.length ? table(['Header', 'Value'], headers.map(({ name, value }) => [name, value]), { label: 'Response headers' })
        : el('p', { class: 'url-detail-note' }, headers ? 'No response headers were recorded for display.'
          : 'Response headers are unavailable in this report.'),
      response?.headersTruncated && el('p', { class: 'url-detail-note' }, 'Some recorded headers could not be retained.')));
}

function headingEvidence(row, headings) {
  return el('div', { class: 'url-detail-subsections' }, headings?.items && el('p', { class: 'url-detail-note' }, 'Recorded from the original HTML.'), pairs([
    ['First H1', measurement(row.h1)], ['H1 count', count(row.h1Count)], ['Word count', count(row.wordCount)],
  ], 'url-detail-facts-bordered'), recordedTable(headings, ['Level', 'Heading'], (entry) => [
    entry.level ? `H${entry.level}` : null, measurement(entry.text),
  ], t('Headings'), 'No headings were recorded.'));
}

function schemaEvidence(data, state) {
  if (!data) return el('p', { class: 'url-detail-note' }, sectionMessage({ state }));
  return el('div', { class: 'url-detail-subsections' }, el('p', { class: 'url-detail-note' }, 'Recorded from the original HTML.'), pairs([
    ['JSON-LD scripts', count(data.jsonLdScripts)], ['Parsed JSON-LD scripts', count(data.validJsonLdScripts)],
    ['Invalid JSON-LD scripts', count(data.invalidJsonLdScripts)], ['Unchecked JSON-LD scripts', count(data.unmeasuredJsonLdScripts)],
    ['Schema types', Array.isArray(data.types) ? data.types.join(', ') || 'None found' : null],
    ['Microdata items', count(data.microdataItems)], ['RDFa items', count(data.rdfaItems)],
  ], 'url-detail-facts-bordered'),
  data.localization?.map(check => el('p', {}, check.entity + ' · ' + check.property + ' · ' + check.state,
    check.expected && ' · Observed ' + check.observed + ' · Expected ' + check.expected, check.queryRedacted && ' · Query hidden')),
  data.typesTruncated && el('p', { class: 'url-detail-note' }, 'The report retains a partial list of schema types.'));
}

function resourcesEvidence(data, markupState, browserState) {
  return el('div', { class: 'url-detail-subsections' },
    el('section', { class: 'url-detail-subsection' }, el('h3', {}, 'Declared in page markup'),
      recordedTable(data?.declared ?? { state: markupState }, ['Resource', t('Type')], (entry) => [observedAddress(entry), entry.type],
        'Declared resources', 'No resources were declared in the recorded markup.')),
    el('section', { class: 'url-detail-subsection' }, el('h3', {}, 'Observed by Chromium'),
      recordedTable(data?.observed ?? { state: browserState }, ['Resource', t('Type'), t('HTTP status'), 'Content-Length', 'Content type', 'Expected', 'Assessment', 'Before redirect'], (entry) => [
        observedAddress(entry), entry.type, entry.status ?? (entry.failed ? 'Request failed' : null),
        Number.isFinite(entry.sizeBytes) ? `${count(entry.sizeBytes)} B` : null, entry.contentType, entry.expectedType, entry.mimeAssessment, entry.requestedUrl,
      ], 'Observed resources', 'No resource requests were recorded.')));
}

function performanceEvidence(row, data, state) {
  data ??= {};
  const milestones = [
    ['Time to First Byte', data.ttfbMs], ['First Contentful Paint', data.fcpMs],
    ['Largest Contentful Paint', data.lcpMs ?? row.lcpMs],
  ];
  const measured = milestones.map(([, value]) => value).filter(Number.isFinite);
  const scale = measured.length > 1 ? Math.max(...measured) : 0;
  const values = [
    ...milestones.map(([label, value]) => {
      if (!Number.isFinite(value) || !scale) return [label, time(value)];
      const bar = el('span', { class: 'bucket-line' });
      bar.style.width = 100 * value / scale + '%';
      return [label, el('span', { class: 'url-timing' },
        el('span', { class: 'bucket-track', 'aria-hidden': 'true' }, bar), time(value))];
    }),
    ['Cumulative Layout Shift',
      Number.isFinite(data.cls ?? row.cls) ? decimals.format(data.cls ?? row.cls) : null],
    ['Interaction to Next Paint', data.inpSynthetic && Number.isFinite(data.inpMs) ? `${time(data.inpMs)} (synthetic interaction)` : time(data.inpMs ?? row.inpMs)],
    ['Total Blocking Time', time(data.tbtMs)],
    ['LCP resource', observedAddress({ url: data.lcpResourceUrl, queryRedacted: data.lcpResourceQueryRedacted })],
    ['LCP candidate type', data.lcpCandidateType],
  ];
  if (!values.some(([, value]) => value != null)) {
    return el('p', { class: 'url-detail-note' },
      state === 'unmeasured' ? 'Browser performance was not measured for this URL.' : 'Performance metrics are unavailable in this report.');
  }
  return el('div', { class: 'url-detail-subsections' },
    el('p', { class: 'url-detail-note' }, 'Lab measurements from the recorded browser run.'),
    pairs(values, 'url-detail-metrics'));
}

function mobileLab(row) {
  const output = el('div', { role: 'status' });
  const input = el('input', { type: 'file', accept: '.json' });
  input.onchange = async () => {
    const file = input.files[0];
    output.replaceChildren();
    if (!file) return;
    try {
      if (file.size > 10 * 1024 * 1024) throw Error('Choose a report up to 10 MiB.');
      const report = JSON.parse(await file.text());
      const lab = report.lighthouseResult ?? report;
      if (!lab.lighthouseVersion || lab.configSettings?.formFactor !== 'mobile' || lab.runtimeError ||
          ![row.url, row.finalUrl].filter(Boolean).includes(lab.finalDisplayedUrl ?? lab.finalUrl)) {
        throw Error('Choose a completed Lighthouse mobile report for this URL.');
      }
      const diagnostics = ['viewport-insight', 'target-size', 'meta-viewport'].flatMap(id => {
        const audit = lab.audits?.[id];
        return audit?.scoreDisplayMode === 'binary' && [0,1].includes(audit.score)
          ? [[id, audit.score ? 'Pass' : t('Review')]] : [];
      });
      output.append(el('p', {}, 'Lighthouse ', String(lab.lighthouseVersion), ' · ', String(lab.fetchTime ?? 'time unavailable')),
        diagnostics.length ? pairs(diagnostics) : 'No applicable mobile diagnostics recorded.');
    } catch (error) { output.textContent = error.message; }
  };
  return el('div', {}, el('p', {}, 'Local lab evidence only. No upload, field data or usability guarantee.'),
    el('label', {}, 'Open a mobile Lighthouse or PageSpeed Insights JSON report', input), output);
}

function privateEvidence(base, url) {
  const root = el('div', { class: 'investigation-stack' }, 'Reading local captures…');
  const endpoint = base + '/captures';
  const labels = { 'http-html': 'HTTP HTML', 'desktop-dom': 'Desktop DOM', 'mobile-dom': 'Mobile DOM',
    'desktop-png': 'Desktop screenshot', 'mobile-png': 'Mobile screenshot' };
  const status = el('p', { role: 'status' });
  const preview = el('div');
  api(endpoint + '?' + new URLSearchParams({ url })).then(data => {
    if (!data) { root.textContent = 'No private captures retained.'; return; }
    root.replaceChildren(el('p', {}, data.used + ' of ' + data.budget + ' bytes used. ' + data.omitted +
      ' records omitted. Files can contain sensitive data. Unlisted sources were not captured.'), status);
    root.append(replayButton(endpoint, url));
    if (data.warc) root.append(el('a', { href: endpoint + '?export=warc', download: true }, 'Export crawl WARC'));
    if (data.warc) root.append(el('a', { href: endpoint + '?export=wacz', download: true }, 'Export crawl WACZ'));
    for (const item of data.items) {
      const file = endpoint + '?item=' + item.id;
      const name = labels[item.kind] ?? item.kind;
      const inspect = async () => {
        try {
          const response = await fetch(file, { cache: 'no-store' });
          if (!response.ok) throw Error('This capture is no longer available.');
          preview.replaceChildren(item.kind.endsWith('-png')
            ? el('img', { src: file, alt: name, width: '480' })
            : el('pre', {}, await response.text()));
        } catch (error) { status.textContent = error.message; }
      };
      root.append(el('div', {}, name, ' · ', item.state, ' · ', item.observed, ' ',
        item.state === 'saved' && [el('button', { type: 'button', onclick: inspect }, 'Inspect ', name), ' ',
          el('a', { href: file + '&download=1', download: true }, t('Export '), name)]));
    }
    root.append(preview, el('details', { class: 'capture-management' },
      el('summary', {}, 'Manage captures for this audit'),
      el('p', {}, 'Deleting captures removes private files for every page in this audit. Text samples and downloaded exports remain.'),
      el('button', { type: 'button', class: 'danger', onclick: () => confirmDeletion('Delete all private captures for this audit?',
        'This removes private captures for every page in this audit. Report text samples and downloaded exports remain.',
        'Delete captures', async () => {
          await api(endpoint, { method: 'DELETE' });
          root.textContent = 'Private captures deleted.';
        }) }, 'Delete all captures for this audit')));
  }).catch(error => { root.textContent = error.message; });
  return root;
}

export function renderUrlDetail(host, payload, options = {}) {
  const { evidence } = payload;
  const response = evidence?.response;
  const row = { ...payload.row,
    status: payload.row.status ?? response?.redirects?.[0]?.status,
    indexability: response?.redirectLoop ? 'redirect-loop' : payload.row.indexability,
  };
  const { coverage, renderStatus, renderIndexability, sourceLabel, measurementLabel, canonicalLabel } = options;
  const title = el('h2', { id: 'crawl-url-title', tabindex: '-1', dir: 'ltr' }, row.url);
  const copied = el('span', { role: 'status' });
  const copy = el('button', { type: 'button', onclick: async () => {
    try {
      await navigator.clipboard.writeText(row.url);
      copied.textContent = t('Copied');
    } catch {
      const range = document.createRange();
      range.selectNodeContents(title);
      const selection = getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      copied.textContent = t('Copy the selected link manually.');
    }
  } }, t('Copy URL'));
  const open = safeAddress(row.url);
  const documentSource = evidence?.documentSourceUrl;
  const sourceHref = documentSource && options.urlHref?.(documentSource);
  const header = el('header', { class: 'url-detail-header' },
    row.title && el('strong', { class: 'url-detail-name', dir: 'auto' }, row.title), title,
    el('div', { class: 'url-detail-meta' }, renderStatus?.(row), renderIndexability?.(row),
      Number.isFinite(row.responseTimeMs) && el('span', { title: t('Response time'), dir: 'ltr' }, time(row.responseTimeMs)),
      copy,
      options.context?.architectureAvailable && el('a', {
        class: 'url-detail-inspect', href: siteArchitectureHref({ url: row.url }),
      }, t('View in Site Architecture')),
      open && el('a', { class: 'url-detail-inspect', href: open, target: '_blank', rel: 'noopener noreferrer' }, t('Open URL'))), copied);
  const notices = [
    row.orphanCandidate === null && el('p', { class: 'investigation-notice' }, t('Incomplete link coverage')),
    row.orphanCandidate && el('p', { class: 'investigation-notice' },
      'Orphan candidate. No inlinks were recorded from the checked pages.',
      Number.isFinite(coverage?.measured) ? ` Pages checked: ${count(coverage.measured)}.` : ''),
    row.error && el('p', { class: 'investigation-notice investigation-problem' }, 'Fetch error: ', row.error),
    sourceHref && el('div', { class: 'investigation-notice' },
      'The document was captured by following a redirect. ',
      el('a', { class: 'url-detail-inspect', href: sourceHref, dataset: { relatedUrl: documentSource } }, 'Inspect the redirect source')),
  ];
  const facts = pairs([
    ...(!row.title ? [[t('Title'), measurement(row.title)]] : []), [t('Meta description'), measurement(row.metaDescription)],
    [t('Final URL'), row.finalUrl === row.url ? t('Same as requested') : address(row.finalUrl)],
    [t('Canonical URL'), row.canonicalState === 'missing' ? 'Missing' : address(row.canonical)],
    [t('Discovery source'), sourceLabel?.(row) || null],
    [t('Shortest observed link distance'), count(row.linkDistance)],
    [t('Crawl scheduling depth'), count(recordedCrawlDepth(row))],
    [t('Link reachability'), crawlReachability[row.reachability] ?? (row.orphanCandidate ? crawlReachability['orphan-candidate'] : crawlReachability.unknown)],
    [t('Recorded URLs linking in'), count(row.inlinkCount)],
    [t('Discovery measurement'), measurementLabel?.(row.measurement) ?? row.measurement],
  ], 'url-detail-summary');
  const external = evidence?.externalLinks;
  const extractions = list(row.customExtraction);
  const recheck = options.context && payload.findings?.total > 0
    && fixValidationAction(options.context, { url: row.url }, t('Re-audit this URL'));
  const markupState = row.measurement && row.measurement !== 'measured' && row.h1Count == null ? 'unmeasured' : 'unavailable';
  const browserState = row.rendered || evidence?.resources?.observed || documentSource ? 'unavailable'
    : evidence || markupState === 'unmeasured' || row.rendered === false ? 'unmeasured' : 'unavailable';
  const advanced = el('div', { class: 'url-detail-sections' },
    evidence?.bingPreferences && disclosure(t('Bing AI preferences'), () => {
      const prefs = evidence.bingPreferences;
      return el('div', {}, pairs([['Training', prefs.training], ['Grounding', prefs.grounding],
        ['robots.txt · __usage_ai-training', prefs.siteTraining],
        ...prefs.declarations.map(d => [d.source + ' · ' + d.agent, d.name + ' · ' + d.value])]),
        el('p', {}, 'Page settings override site training. Grounding is page-only. DisallowExtended limits grounding to Microsoft experiences. Preferences do not prove usage or affect search eligibility.'),
        el('a', { href: 'https://www.bing.com/webmasters/help/new-ai-preferences-2t1cc16d', rel: 'noreferrer', target: '_blank' },
          'Bing transition · enforcement from Feb 1, 2027 · NoCache and NoArchive transition Mar 1 · temporary preferences expire Sep 30'));
    }),
    disclosure(t('HTTP response and redirects'), () => responses(row, response)),
    disclosure(t('Indexability and directives'), () => pairs([
      [t('Indexability'), renderIndexability?.(row)], ['Canonical status', canonicalLabel?.(row.canonicalState)],
      ...(row.canonicalEvidence?.sources || []).map(s => [s.source+' canonical',(s.destination || 'Invalid') + (s.queryRedacted ? ' (query hidden)' : '')]),
      ['Robots directives', Array.isArray(row.robotsDirectives) ? row.robotsDirectives.join(', ') || 'None observed' : null],
      ...(coverage?.mobilePageLimit ? [[t('Mobile layout'), row.mobileLayout ?
        'Viewport ' + row.mobileLayout.viewportWidth + ' px · document ' + row.mobileLayout.documentWidth + ' px' :
        t('Not measured')]] : []),
      ['Rendered HTML', row.rendered ? 'Captured' : browserState === 'unmeasured' ? 'Unmeasured' : null],
    ], 'url-detail-facts-bordered')),
    disclosure(t('Headings'), () => headingEvidence(row, evidence?.headings ?? { state: markupState }), { size: evidence?.headings?.total }),
    disclosure(t('Keyphrases'), () => {
      const t=row.topics;
      if (!t) return el('p',{},'No ranked text sample. Enable text analysis on a new crawl.');
      return el('div',{class:'stack'},el('p',{},t.state+' · '+(t.language || 'unknown language')+' · '+(t.words??0)+' words'+(t.limited?' · limited':'')+
        '. Main content, excluding navigation. First 16 KiB or 2,048 words. Importance = frequency × phrase length. Top 10 non-overlapping suggestions, independent of targets and scores.'),
        (t.results||[]).map(r=>el('p',{dir:'auto'},el('strong',{},r.phrase),' · '+r.frequency+' occurrences · importance '+r.importance,el('br'),r.excerpt)),
        t.results?.length>0 && el('button',{onclick:()=>download('keyphrases.json', JSON.stringify(t,null,2))},'Export keyphrases'));
    }),
    disclosure(t('JSON-LD editor'), () => markupEditor(row, evidence)),
    disclosure(t('Structured data'), () => schemaEvidence(evidence?.structuredData, markupState)),
    extractions.length > 0 && disclosure(t('Custom extraction'), () => extractionEvidence(extractions), { size: extractions.length }),
    el('div', { id: 'crawl-url-links', class: 'url-detail-sections' },
      linkSection('inlinks', observation(payload.inlinks), options),
      linkSection('outlinks', observation(payload.outlinks), { ...options, distinctOutlinks: row.internalOutlinkCount }),
      disclosure(t('External links'), () => el('div', {},
        Number.isFinite(row.externalOutlinkCount) && el('p', { class: 'url-detail-note' },
          `Distinct external destinations in the original HTML: ${count(row.externalOutlinkCount)}.`),
        recordedTable(external ?? { state: markupState }, ['Target URL', 'Anchor text', t('Type')], (entry) => [
          observedAddress(entry), entry.anchor || null, entry.nofollow ? 'Nofollow' : 'Follow',
        ], t('External links'), 'No external links were recorded.')), { size: external?.total })),
    coverage?.privateCaptures && options.context?.base?.startsWith('/api/audits/') &&
      disclosure(t('Private captures'), () => privateEvidence(options.context.base, row.url)),
    disclosure(t('Mobile lab diagnostics'), () => mobileLab(row)),
    disclosure(t('Page resources'), () => resourcesEvidence(evidence?.resources, markupState, browserState)),
    disclosure(t('Performance'), () => performanceEvidence(row, evidence?.performance, browserState)));
  const issues = findingsSection(observation(payload.findings), { ...options, row });
  const targets = [issues.querySelector('h3'), ...advanced.querySelectorAll('summary')];
  const section = el('select', { 'aria-label': t('URL evidence section') },
    targets.map(target => el('option', {}, target.firstElementChild?.textContent ?? target.textContent)));
  const jump = el('form', { class: 'url-evidence-jump' }, section, el('button', { type: 'submit' }, t('Jump to section')));
  jump.onsubmit = event => {
    event.preventDefault();
    const target = targets[section.selectedIndex];
    if (!target) return;
    if (target.matches('summary')) target.parentElement.open = true;
    target.focus({ preventScroll: true });
    target.scrollIntoView({ block: 'start' });
  };
  host.replaceChildren(
    el('section', { class: 'url-detail', 'aria-labelledby': title.id }, header, ...notices,
      el('div', { class: 'url-detail-tools' }, jump, recheck), issues, facts,
      disclosure(t('Search result preview'), () => snippet(row)), targetEditor(row, options.context), crux(row.url), advanced));
  return title;
}
