import { isolateLtr, t } from './locale.js';
import { api, safeAddress, savedSegments, crawlReachability, el, icon, recordedCrawlDepth, table, urlDetailHref } from './core.js';
import { createArchitectureGraph, discoveryWindow, sunburst, exportMap } from './architecture-graph.js';

const pageSize = 36;
const number = new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 });
const quantity = (value) => Number.isFinite(value) ? number.format(value) : t('Unavailable');
const scopeHash = 'site-architecture';
const indexabilityNames = {
  indexable: t('Indexable'),
  noindex: 'Noindex',
  'robots-blocked': t('Blocked by robots.txt'),
  'canonical-elsewhere': t('Canonical elsewhere'),
  redirect: t('Redirect'),
  'redirect-loop': t('Redirect loop'),
  'http-status': 'HTTP error',
  'non-html': t('Non-HTML or empty'),
  'not-fetched': t('Not fetched'),
};
const measurementNames = {
  measured: t('Measured'),
  'not-fetched': t('Not fetched'),
  'depth-limit': 'Beyond the crawl depth limit',
  'fetch-failed': 'Fetch failed',
  'redirect-policy-blocked': 'Redirect blocked by crawl policy',
  filtered: 'Excluded by crawl filters',
  'robots-blocked': t('Blocked by robots.txt'),
  nofollow: 'Discovered through nofollow links only',
};
const issueNames = {
  broken: t('Broken link targets'),
  orphan: t('Orphan candidates'),
  unmeasured: t('Unmeasured URLs'),
  deep: t('4 or more observed clicks'),
  weak: t('Weaker internal links'),
};

function button(name, action, attrs = {}) {
  return el('button', { type: 'button', onclick: action, ...attrs }, name);
}

function select(id, label, options) {
  const control = el('select', { id }, options.map(([value, name]) => el('option', { value }, name)));
  return [control, el('div', { class: 'field' }, el('label', { for: id }, label), control)];
}

function status(node) {
  const { status, finalStatus } = node;
  if (!Number.isInteger(status)) return Number.isInteger(finalStatus) ? `HTTP ${finalStatus}` : t('Unavailable');
  return finalStatus && finalStatus !== status ? `HTTP ${status} → ${finalStatus}` : `HTTP ${status}`;
}

function address(node) {
  return node.displayUrl || node.url;
}

function linkedFixes(context, node) {
  const matches = [];
  function add(ruleIds, label) {
    const rule = ruleIds.find((id) => context.fixesByRule?.has(id));
    if (rule) matches.push(el('a', { href: '#fix-' + rule }, label));
  }
  if (node.brokenInlinkCount || node.brokenOutlinkCount) {
    add(['links-broken-internal'], 'Review broken-link fixes');
  }
  if (node.orphanCandidate) {
    const rules = ['crawl-sitemap-orphan-urls'];
    if (context.fixesByRule?.get('links-orphan-pages')?.status === 'fail') rules.push('links-orphan-pages');
    add(rules, 'Review orphan findings');
  }
  if (node.linkDistance > 3) add(['links-depth'], 'Review depth findings');
  return matches;
}

export function renderArchitecture(host, context) {
  const endpoint = context.base + '/crawl';
  const header = el('header', { class: 'report-section-heading architecture-header' },
    el('h2', { tabindex: '-1' }, t('Site Architecture Explorer')),
    el('div', { class: 'row' },
      el('a', { href: '#crawl-explorer' }, t('Browse URL inventory')),
      document.fullscreenEnabled && button(t('Full screen'), async event => {
        const control = event.currentTarget;
        try {
          if (document.fullscreenElement === root) await document.exitFullscreen();
          else await root.requestFullscreen();
        } catch { control.textContent = 'Full screen unavailable'; }
      })));
  const findings = el('div', { class: 'architecture-findings' });
  const histogram = el('div', { class: 'architecture-depth', role: 'group', 'aria-label': t('URLs by link distance') });
  const overview = el('div', { class: 'architecture-overview', hidden: true }, findings, histogram);
  const search = el('input', { id: 'architecture-search', type: 'search', autocomplete: 'off', maxlength: 200,
    'aria-label': t('Search URLs'), placeholder: t('URL or page title') });
  const searchBox = el('form', { class: 'architecture-search', role: 'search', 'aria-label': t('Search site architecture') }, search);
  const [httpClass, httpField] = select('architecture-http', t('HTTP status'), [
    ['', t('Any status')], ['2xx', t('2xx Success')], ['3xx', t('3xx Redirect')], ['4xx', t('4xx Client error')],
    ['5xx', t('5xx Server error')], ['none', t('No HTTP response')],
  ]);
  const [indexability, indexField] = select('architecture-indexability', t('Indexability'),
    [['', t('Any outcome')], ...Object.entries(indexabilityNames)]);
  const [issue, issueField] = select('architecture-issue', t('Finding'),
    [['', t('Any finding')], ...Object.entries(issueNames)]);
  const [group, groupField] = select('architecture-group', t('URL folder'), [['', t('All folders')]]);
  const [depth, depthField] = select('architecture-depth', t('Link distance'), [['', t('Any distance')]]);
  const extraDepth = el('input', { id: 'architecture-other-depth', type: 'number', min: 0, step: 1, inputmode: 'numeric' });
  const extraDepthField = el('div', { class: 'field', hidden: true }, el('label', { for: extraDepth.id }, 'Enter another distance'), extraDepth);
  const site = safeAddress(context.result.url ?? context.audit?.startUrl);
  const segments = site ? savedSegments('sonjoo.inventory.segments.' + new URL(site).origin)
    .filter((entry) => !entry.profile || entry.profile === context.result.run?.siteProfile?.id) : [];
  const [segment, segmentField] = select('architecture-segment', t('Saved segment'),
    [['', t('All URLs')], ...segments.map((entry, index) => [String(index), entry.name])]);
  const schedulingDepth = el('input', { id: 'architecture-crawl-depth', type: 'number', min: 0, max: 10000, step: 1 });
  const filterHint = el('p', { class: 'muted', hidden: true });
  const filters = el('div', { id: 'architecture-filters', hidden: true },
    el('div', { class: 'architecture-filter-fields' }, groupField, depthField, extraDepthField,
      httpField, indexField, issueField, segmentField,
      el('div', { class: 'field' }, el('label', { for: schedulingDepth.id }, t('Scheduling depth')), schedulingDepth),
      button(t('Clear filters'), () => {
        for (const control of Object.values(fields)) control.value = '';
        extraDepth.value = '';
        refreshView();
      })), filterHint);
  const hierarchy = button(t('Link distance'), () => changeMode('hierarchy'), { 'aria-pressed': 'true' });
  const network = button(t('Link network'), () => changeMode('network'), { 'aria-pressed': 'false', disabled: true });
  const layouts = new Map([['hierarchy', hierarchy], ['network', network]]);
  for (const [id, label] of [['crawl', t('Crawl tree')], ['radial', t('Radial crawl')], ['directory', t('Directory tree')], ['sunburst', t('Sunburst')], ['force', t('Force diagram')]]) {
    layouts.set(id, button(label, () => changeMode(id), { 'aria-pressed': 'false' }));
  }
  const modes = el('div', { class: 'architecture-mode', role: 'group', 'aria-label': t('View by') }, [...layouts.values()]);
  const filterCount = el('span');
  const filterToggle = button([el('span', {}, t('Filters')), filterCount, icon('chevronDown', 15)], () => {
    filters.hidden = !filters.hidden;
    filterToggle.setAttribute('aria-expanded', String(!filters.hidden));
    rememberView();
  }, { 'aria-controls': filters.id, 'aria-expanded': 'false' });
  const controls = el('div', { class: 'architecture-controls' },
    el('div', { class: 'architecture-toolbar' }, searchBox, filterToggle, modes), filters);
  const fields = { statusClass: httpClass, indexability, issue, group, depth, schedulingDepth, segment };
  const coverage = el('p', { class: 'architecture-note' });
  const progress = el('p', { class: 'architecture-status', role: 'status' }, 'Loading site architecture…');
  const error = el('div', { class: 'architecture-note', hidden: true });
  const graph = createArchitectureGraph({ onSelect: (url) => selectUrl(url) });
  const inspector = el('section', { class: 'panel architecture-inspector', 'aria-label': t('URL and links') });
  const radial = el('section', { class: 'architecture-radial panel', 'aria-label': t('Sunburst'), hidden: true });
  let branchUrls;
  let start;
  const graphPanel = el('div', { class: 'architecture-diagram-panel', hidden: true }, graph.element, radial);
  const workspace = el('div', { class: 'architecture-workspace', hidden: true }, graphPanel, inspector);
  const resultsHeading = el('h3', { id: 'architecture-urls-title', tabindex: '-1' }, t('URLs in this view'));
  const resultRows = el('div');
  const previous = button('Previous URLs', () => changePage(-1));
  const next = button('Next URLs', () => changePage(1));
  const pagination = el('nav', { class: 'architecture-actions', 'aria-label': 'Architecture pages' }, previous, next);
  const results = el('section', { class: 'panel architecture-results', 'aria-labelledby': resultsHeading.id, hidden: true },
    resultsHeading, resultRows, pagination);
  const jump = button(t('Jump to URL table'), () => resultsHeading.focus(), { hidden: true });
  const downloads = el('div', { class: 'architecture-actions', hidden: true },
    ...['svg', 'html'].map(format => button(t('Export ') + format.toUpperCase(), () => {
      const current = branchUrls ? branchUrls.map(url => nodes.get(url)) : [...nodes.values()];
      const caption = [isCrawl() && pathTitle(), progress.textContent, branchUrls && radial.querySelector('h3').textContent,
        branchUrls && branchUrls.length + ' URLs in branch'].filter(Boolean).join(' · ');
      exportMap({ mode, nodes: current, edges: data.edges, focusUrl: focusedUrl, selectedUrl,
        radial: branchUrls ? radial : null, caption }, format);
    })));
  const root = el('div', { class: 'architecture-explorer' }, header,
    el('div', { class: 'architecture-instruments' }, overview, controls,
      el('div', { class: 'architecture-readout' }, progress, jump, downloads), coverage), error, workspace, results);
  root.addEventListener('fullscreenchange', () => {
    header.querySelector('button').textContent = document.fullscreenElement === root ? t('Exit full screen') : t('Full screen');
  });
  root.addEventListener('click', event => {
    if (document.fullscreenElement === root && event.target.closest('a[href^="#"]')) document.exitFullscreen();
  });
  host.replaceChildren(root);

  let mode = 'hierarchy';
  let data;
  let selectedUrl;
  let focusedUrl;
  let offset = 0;
  let controller;
  let searchTimer;
  let renderedHash;
  let previousRequest;
  let nodes = new Map();
  let observedDistances = null;
  const issueButtons = [
    ['broken', 'brokenTargets', 'Recorded links to URLs that returned an error'],
    ['orphan', 'orphanCandidates', 'No incoming links from the pages checked'],
    ['unmeasured', 'unmeasured', 'Discovered but without a measured page'],
  ].map(([key, field, description]) => {
    const count = el('strong');
    const name = issueNames[key];
    const control = button([el('span', {}, name), count], () => {
      issue.value = issue.value === key ? '' : key;
      refreshView();
    }, { 'aria-pressed': 'false', title: description, dataset: { finding: key } });
    findings.append(control);
    return { key, field, control, count };
  });

  function setMode(value) {
    mode = value;
    for (const [id, control] of layouts) control.setAttribute('aria-pressed', String(mode === id));
  }

  function changeMode(value) {
    if (value === mode) return;
    clearTimeout(searchTimer);
    const wasLens = mode === 'network';
    setMode(value);
    focusedUrl = value === 'network' ? selectedUrl : undefined;
    if (wasLens || focusedUrl) offset = 0;
    load();
  }

  function refreshView() {
    clearTimeout(searchTimer);
    if (mode === 'network') setMode('hierarchy');
    focusedUrl = undefined;
    offset = 0;
    load();
  }

  function changePage(step) {
    offset += step * pageSize;
    load({ focusResults: true });
  }

  function explore(url) {
    clearTimeout(searchTimer);
    setMode('network');
    focusedUrl = url;
    selectedUrl = url;
    offset = 0;
    load({ focusGraph: true });
  }

  function selectUrl(url, focus = false) {
    if (!nodes.has(url) || url === selectedUrl && !focus) return;
    selectedUrl = url;
    rememberView();
    graph.select(url);
    renderInspector();
    for (const row of resultRows.querySelectorAll('button[data-architecture-url]')) {
      row.setAttribute('aria-pressed', String(row.dataset.architectureUrl === url));
    }
    if (focus) {
      const heading = inspector.querySelector('h3');
      heading?.focus({ preventScroll: true });
      heading?.scrollIntoView({ block: 'nearest' });
    }
  }

  function rememberView() {
    if (host.hidden) return;
    const values = Object.fromEntries(Object.entries(fields).map(([key, control]) => [key, control.value]));
    history.replaceState({ architecture: { mode, start, selectedUrl, focusedUrl, offset, search: search.value, values, observedDistances,
      expanded: !filters.hidden, segment: segments[segment.value]?.query } }, '');
  }

  function replaceOptions(control, first, options) {
    const current = control.value;
    control.replaceChildren(el('option', { value: '' }, first),
      ...options.map(([value, name]) => el('option', { value }, name)));
    if (current && !options.some(([value]) => String(value) === current)) control.append(el('option', { value: current }, current));
    control.value = current;
  }

  function renderOverview() {
    const unknown = !data.coverage.graphAvailable;
    for (const { key, field, control, count } of issueButtons) {
      count.textContent = key !== 'unmeasured' && unknown ? '—' : quantity(data.summary[field]);
      control.disabled = key !== 'unmeasured' && unknown;
      control.setAttribute('aria-pressed', String(key === issue.value));
    }
    overview.hidden = false;
    network.disabled = unknown || nodes.size === 0;
    layouts.get('force').disabled = unknown;
    if (unknown && ['network', 'force'].includes(mode)) setMode('hierarchy');
    replaceOptions(group, t('All folders'), data.groups.map(({ key, label, count }) => [key, `${label} (${quantity(count)})`]));
    const distance = observedDistances;
    const distances = distance ? data.linkDistances ?? [] : data.depths;
    hierarchy.textContent = distance ? t('Link distance') : 'Recorded crawl depth';
    depthField.firstElementChild.textContent = hierarchy.textContent;
    extraDepthField.firstElementChild.textContent = distance ? 'Enter another distance' : 'Enter another recorded depth';
    issue.querySelector('option[value="deep"]').textContent = distance ? issueNames.deep : 'Recorded depth 4 or more';
    replaceOptions(depth, distance ? t('Any distance') : 'Any recorded depth', distances.map(({ depth, count }) =>
      [depth ?? 'unknown', `${depth == null ? t('Unknown') : depth} (${quantity(count)})`]));
    const active = Object.values(fields).filter(control => control.value).length;
    filterCount.textContent = active ? String(active) : '';
    const label = t(distance ? 'URLs by link distance' : 'URLs by recorded depth');
    const limit = 8;
    const levels = distances.slice(0, limit);
    const maximum = Math.max(1, ...levels.map(entry => entry.count));
    const focused = histogram.contains(document.activeElement) ? document.activeElement.dataset.depth : null;
    histogram.hidden = !levels.length;
    histogram.setAttribute('aria-label', label);
    histogram.replaceChildren(el('span', {}, label,
      el('small', {}, distances.length > limit ? t('First 8 groups') : t('Entire audit'))),
      el('div', {}, levels.map(entry => {
        const key = String(entry.depth ?? 'unknown');
        const total = quantity(entry.count);
        const value = entry.depth == null ? t('Unknown') : distance
          ? t(entry.depth === 1 ? '{count} click' : '{count} clicks', { count: entry.depth }) : `Depth ${entry.depth}`;
        const name = `${total} ${entry.count === 1 ? 'URL' : t('URLs')} · ${value}`;
        const bar = el('span', { class: 'bucket-line' });
        bar.style.height = 100 * entry.count / maximum + '%';
        return button([el('strong', {}, total), el('span', { class: 'sr-only' }, entry.count === 1 ? 'URL' : t('URLs')),
          el('span', { class: 'bucket-track', 'aria-hidden': 'true' }, bar), el('span', {}, value)], () => {
          depth.value = depth.value === key ? '' : key;
          refreshView();
        }, { 'aria-pressed': depth.value === key, title: name, dataset: { depth: key } });
      })));
    if (focused) histogram.querySelector(`button[data-depth="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
    extraDepthField.hidden = !((distance ? data.linkDistanceCount : data.depthCount) > distances.length);
    filterHint.hidden = !(data.groupCount > data.groups.length);
    if (!filterHint.hidden) {
      filterHint.textContent = `Showing ${quantity(data.groups.length)} of ${quantity(data.groupCount)} folders. Search for a folder path to find other URLs.`;
    }
    const notes = [];
    if (isCrawl()) notes.push(pathTitle() + '.', t('Only visible URLs are linked. Missing paths do not prove a URL is unreachable.'));
    if (mode === 'directory') notes.push('Folders group visible URLs by path up to six levels. Branches show containment only.');
    if (mode === 'force') notes.push('Spacing reflects the visible links only. It is not a measure of page importance.');
    if (unknown) notes.push('No internal-link graph was recorded for this audit. Recorded URL and HTTP data are still available.');
    else if (data.coverage.limited) notes.push(t('Crawl coverage is incomplete. Orphan candidates reflect only checked pages.'));
    else notes.push(t('Link evidence covers checked pages only.'));
    if (!distance) notes.push('This saved report shows the depth recorded during scheduling. Shortest link distance is unavailable.');
    else if (data.scope?.mode === 'list') notes.push('A URL list has no single starting page for measuring click distance.');
    else notes.push(t('Link distance counts the shortest observed path from the starting URL.'));
    if (issue.value === 'broken') notes.push('Showing recorded broken destinations. Explore a URL’s links to see the referring pages.');
    if (issue.value === 'weak') notes.push('This filter shows indexable pages among the lowest recorded internal link scores for this crawl.');
    coverage.textContent = notes.join(' ');
  }

  function relationships(node, incoming) {
    const own = incoming ? 'targetUrl' : 'sourceUrl';
    const other = incoming ? 'sourceUrl' : 'targetUrl';
    const pairs = data.edges.filter((edge) => edge[own] === node.url && nodes.has(edge[other]) && (!branchUrls || branchUrls.includes(edge[other])));
    const total = data.focused?.url === node.url ? data.focused[incoming ? 'incoming' : 'outgoing'] : null;
    const entries = pairs.slice(0, 8).map((edge) => {
      const neighbor = nodes.get(edge[other]);
      const kinds = [
        edge.followed ? `${quantity(edge.followed)} followed` : '',
        edge.nofollow ? `${quantity(edge.nofollow)} nofollow` : '',
        Number.isInteger(edge.brokenLinkStatus) ? `Recorded link check HTTP ${edge.brokenLinkStatus}` : '',
      ].filter(Boolean).join(' · ');
      return el('li', {}, button(address(neighbor), () => selectUrl(neighbor.url, true), { dir: 'ltr' }),
        kinds && el('span', { class: 'muted' }, kinds));
    });
    const unavailable = !data.coverage.graphAvailable;
    const description = unavailable ? t('Link evidence is unavailable.')
      : Number.isFinite(total) ? t('{shown} of {total} recorded connections shown', { shown: quantity(entries.length), total: quantity(total) })
        : entries.length ? t('Recorded connections to URLs in this view') : t('No connections to other URLs in this view');
    return el('div', { class: 'architecture-relationship' }, el('h4', {}, incoming ? t('Links to this URL') : t('Links from this URL')),
      el('p', { class: 'muted' }, description), entries.length ? el('ul', {}, entries) : null);
  }

  const isCrawl = () => mode === 'crawl' || mode === 'radial';
  const pathTitle = () => start ? t('Exploratory tree · visible followed links from {url}', {url: address(nodes.get(start))})
    : t('Recorded first discovery · separate roots include URLs without a visible parent');

  function showMap() {
    if (!data.nodes.some(node => node.url === start)) start = undefined;
    nodes = discoveryWindow(data.nodes, data.edges, isCrawl() ? start : undefined);
    renderOverview();
    branchUrls = null;
    radial.hidden = !['sunburst', 'radial'].includes(mode);
    radial.setAttribute('aria-label', mode === 'radial' ? t('Radial crawl') : t('Sunburst'));
    graph.element.hidden = !radial.hidden;
    if (radial.hidden) graph.update({ mode, nodes: [...nodes.values()], edges: data.edges, focusUrl: focusedUrl, selectedUrl });
    else if (nodes.size) sunburst(radial, { nodes: [...nodes.values()], matches: data.matches }, (urls, browse) => {
      branchUrls = urls;
      if (!urls.includes(selectedUrl)) selectUrl(urls[0]);
      else renderInspector();
      renderResults();
      if (browse) resultsHeading.focus();
    }, isCrawl());
  }

  function changeRoot(url) {
    start = url;
    showMap();
    renderInspector();
    renderResults();
    rememberView();
    inspector.querySelector('h3').focus();
  }

  function discoveryPath(node) {
    const path = [];
    for (let at = node; at; at = nodes.get(at.pathParent)) path.unshift(at);
    return el('section', { class: 'discovery-path' },
      el('h4', {}, start ? t('Exploratory path') : t('First discovery')),
      el('ol', {}, path.map(at => el('li', {}, el('a', { dir: 'ltr', href: urlDetailHref(at.url, renderedHash ?? scopeHash) },
        address(at)), ' · ', at.pathSource))),
      el('div', { class: 'architecture-actions' },
        button(t('Start here'), () => changeRoot(node.url), { disabled: start === node.url || !data.coverage.graphAvailable }),
        start && button(t('Reset to recorded tree'), () => changeRoot())));
  }

  function renderInspector() {
    const node = nodes.get(selectedUrl);
    if (!node) {
      inspector.replaceChildren(el('h3', {}, t('URL and links')), el('p', {}, 'Select a URL to see its recorded relationships.'));
      return;
    }
    const measured = measurementNames[node.measurement] ?? t('Unavailable');
    const count = (value) => data.coverage.graphAvailable ? quantity(value) : t('Unavailable');
    const score = Number.isFinite(node.linkScore) ? `${quantity(node.linkScore)}/100` : t('Unavailable');
    const facts = [
      [t('HTTP status'), status(node)], [t('Indexability'), indexabilityNames[node.indexability] ?? t('Unavailable')],
      [t('Shortest observed link distance'), quantity(node.linkDistance)],
      [t('Crawl scheduling depth'), quantity(recordedCrawlDepth(node))],
      [t('Link reachability'), crawlReachability[node.reachability] ?? (node.orphanCandidate ? crawlReachability['orphan-candidate'] : crawlReachability.unknown)],
      [t('Evidence'), measured],
      [t('Internal link score'), el('span', { title: 'Relative internal link strength in this audit' }, score)],
      [t('Recorded URLs linking in'), count(node.inlinkCount)], [t('Internal destinations'), count(node.internalOutlinkCount)],
    ];
    const linkCheck = Number.isInteger(node.brokenLinkStatus);
    if (linkCheck) facts.splice(1, 0, [t('Recorded link check'), `HTTP ${node.brokenLinkStatus}`]);
    const notes = [
      node.brokenInlinkCount > 0 && (linkCheck
        ? 'A recorded link check observed an error on an incoming link.'
        : 'A recorded internal link points to this URL and its response was an error.'),
      node.brokenOutlinkCount > 0 && (node.brokenOutlinkCount === 1
        ? 'One linked destination returned an error.'
        : `${quantity(node.brokenOutlinkCount)} linked destinations returned errors.`),
      node.orphanCandidate && 'Orphan candidate. No incoming links were recorded from the checked pages.',
      node.reachability === 'unreachable-linked' && 'The checked pages contain links to this URL, but no recorded internal-link path connects it to the starting URL.',
      node.inlinkCount === 1 && node.indexability === 'indexable' && node.url !== data.scope.entry
        && 'One checked page links here. If this URL is important, consider linking to it from another relevant page.',
      node.linkDistance > 3 && 'The shortest observed path takes four or more clicks. Review whether a more prominent page should link here.',
      !observedDistances && recordedCrawlDepth(node) > 3
        && 'This URL has a recorded crawl scheduling depth of four or more. Review the recorded incoming links to see how visitors may reach it.',
    ];
    inspector.replaceChildren(
      el('h3', { tabindex: '-1' }, t('URL and links')),
      el('p', { class: 'architecture-inspector-url', dir: 'ltr', title: address(node) }, address(node)),
      ...(node.queryRedacted ? [el('p', { class: 'muted' }, 'Query withheld')] : []),
      ...(node.title ? [el('p', { class: 'architecture-inspector-title', dir: 'auto' }, node.title)] : []),
      el('div', { class: 'architecture-actions' },
        el('a', { href: urlDetailHref(node.url, renderedHash ?? scopeHash) }, t('Open URL details')),
        button(t('Explore this URL’s links'), () => explore(node.url), { disabled: !data.coverage.graphAvailable || focusedUrl === node.url })),
      ...(isCrawl() ? [discoveryPath(node)] : []),
      el('dl', { class: 'architecture-facts' }, facts.map(([key, value]) => el('div', {}, el('dt', {}, key), el('dd', {}, value)))),
      ...notes.filter(Boolean).map((note) => el('p', { class: 'architecture-note' }, note)),
      el('div', { class: 'architecture-relationships' }, relationships(node, true), relationships(node, false)),
      el('div', { class: 'architecture-actions' }, linkedFixes(context, node)));
  }

  function renderResults() {
    const selected = nodes.get(selectedUrl);
    const rows = branchUrls ? branchUrls.map(url => nodes.get(url)) : [...nodes.values()];
    const lens = Boolean(focusedUrl) && data.focused?.url === focusedUrl;
    pagination.hidden = lens || rows.length < nodes.size || data.matches <= pageSize;
    previous.disabled = offset === 0;
    next.disabled = offset + pageSize >= data.matches;
    resultRows.replaceChildren(
      ...(lens ? [button('Browse all matching URLs', refreshView)] : []),
      table(['URL', hierarchy.textContent, t('HTTP status'), t('Indexability'), t('URLs linking in'), t('Link score')], rows.map((node) => [
        button(address(node), () => selectUrl(node.url, true), {
          class: 'architecture-result-url', dir: 'ltr', 'aria-pressed': String(selected === node), dataset: { architectureUrl: node.url },
        }), quantity(observedDistances === false ? node.depth : node.linkDistance), status(node), indexabilityNames[node.indexability] ?? t('Unavailable'),
        data.coverage.graphAvailable ? quantity(node.inlinkCount) : t('Unavailable'), quantity(node.linkScore),
      ]), { label: 'Recorded URL evidence' }));
  }

  async function load({ focusResults = false, focusGraph = false } = {}) {
    const params = new URLSearchParams({ view: 'architecture', limit: String(pageSize) });
    const query = search.value.trim();
    if (query) params.set('q', query);
    for (const [key, control] of Object.entries(fields)) {
      if (!control.value) continue;
      if (key === 'segment') {
        for (const [name, value] of new URLSearchParams(segments[segment.value].query)) {
          if (!['order', 'sort'].includes(name)) params.set('segment.' + name, value);
        }
      } else if (key === 'schedulingDepth') params.set('depth', control.value);
      else if (key === 'depth' && observedDistances !== false) params.set('linkDistance', control.value);
      else if (key === 'issue' && control.value === 'deep' && observedDistances !== false) params.set(key, 'deep-links');
      else params.set(key, control.value);
    }
    if (focusedUrl) params.set('focus', focusedUrl);
    if (offset) params.set('offset', offset);
    const href = `${endpoint}?${params}`;
    controller?.abort();
    const current = new AbortController();
    controller = current;
    previousRequest = href;
    workspace.setAttribute('aria-busy', 'true');
    results.setAttribute('aria-busy', 'true');
    downloads.hidden = true;
    progress.textContent = t('Loading architecture view…');
    error.hidden = true;
    try {
      const nextData = await api(href, { signal: current.signal });
      if (current.signal.aborted || !root.isConnected) return;
      const historicalDeepLink = observedDistances === null && issue.value === 'deep' && !Object.hasOwn(nextData, 'linkDistances');
      observedDistances = Object.hasOwn(nextData, 'linkDistances');
      if (historicalDeepLink) {
        await load({ focusResults, focusGraph });
        return;
      }
      data = nextData;
      nodes = new Map(data.nodes.map((node) => [node.url, node]));
      selectedUrl = [selectedUrl, focusedUrl, data.scope.entry].find((url) => nodes.has(url)) ?? nodes.keys().next().value;
      const lens = Boolean(focusedUrl) && data.focused?.url === focusedUrl;
      showMap();
      jump.hidden = workspace.hidden = results.hidden = !nodes.size;
      downloads.hidden = graphPanel.hidden = !nodes.size;
      const count = nodes.size;
      const connections = data.links?.truncated ? ' Additional connections are available in URL details.' : '';
      if (!count) progress.textContent = t('No recorded URLs match these filters.');
      else if (lens && !data.coverage.graphAvailable) progress.textContent = 'Showing the selected URL. Link evidence is unavailable.';
      else if (lens) progress.textContent = `${quantity(count)} ${count === 1 ? 'URL' : t('URLs')} shown in the link network.${connections}`;
      else if (data.matches === 1) progress.textContent = '1 matching URL.' + connections;
      else progress.textContent = t('Showing {range} of {count} matching URLs.', {
        range: isolateLtr(quantity(offset + 1) + '–' + quantity(offset + count)), count: quantity(data.matches),
      }) + connections;
      rememberView();
      renderInspector();
      renderResults();
      if (focusResults && !host.hidden && count) resultsHeading.focus({ preventScroll: true });
      if (focusGraph && !host.hidden && selectedUrl) graph.select(selectedUrl, { focus: true });
    } catch (issue) {
      if (current.signal.aborted || !root.isConnected) return;
      previousRequest = undefined;
      jump.hidden = workspace.hidden = results.hidden = true;
      progress.textContent = '';
      error.hidden = false;
      error.replaceChildren(el('p', { role: 'alert' }, issue.message || 'This view could not be loaded.'),
        button('Retry loading architecture', () => load()),
        ...(focusedUrl ? [button('Browse all matching URLs', refreshView)] : []));
    } finally {
      if (current === controller) {
        workspace.removeAttribute('aria-busy');
        results.removeAttribute('aria-busy');
      }
    }
  }

  searchBox.addEventListener('submit', (event) => {
    event.preventDefault();
    refreshView();
  });
  search.addEventListener('input', () => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(refreshView, 300);
  });
  for (const control of Object.values(fields)) control.addEventListener('change', refreshView);
  extraDepth.addEventListener('change', () => {
    if (!extraDepth.value || !extraDepth.reportValidity()) return;
    const value = String(extraDepth.valueAsNumber);
    if (![...depth.options].some((option) => option.value === value)) {
      depth.append(el('option', { value }, value));
    }
    depth.value = value;
    extraDepth.value = '';
    refreshView();
  });

  return function openHash(hash) {
    if (hash !== scopeHash && !hash.startsWith(scopeHash + '?')) return false;
    if (renderedHash !== hash) {
      clearTimeout(searchTimer);
      const params = new URLSearchParams(hash.slice(scopeHash.length + 1));
      focusedUrl = params.get('url') || undefined;
      selectedUrl = focusedUrl;
      search.value = '';
      extraDepth.value = '';
      for (const [key, control] of Object.entries(fields)) control.value = key === 'issue' ? params.get('issue') ?? '' : '';
      offset = 0;
      setMode(focusedUrl ? 'network' : 'hierarchy');
      const saved = history.state?.architecture;
      if (saved && layouts.has(saved.mode)) {
        setMode(saved.mode);
        search.value = saved.search;
        selectedUrl = saved.selectedUrl;
        start = saved.start;
        focusedUrl = saved.focusedUrl;
        observedDistances = saved.observedDistances;
        offset = saved.offset;
        filters.hidden = !saved.expanded;
        filterToggle.setAttribute('aria-expanded', String(!filters.hidden));
        for (const [key, control] of Object.entries(fields)) {
          const value = saved.values[key];
          if (!value) continue;
          if (control === group || control === depth) control.append(el('option', { value }, value));
          if (control !== segment || segments[value]?.query === saved.segment) control.value = value;
        }
      }
      renderedHash = hash;
      load();
    } else if (!previousRequest) {
      renderedHash = hash;
      load();
    } else rememberView();
    return false;
  };
}
