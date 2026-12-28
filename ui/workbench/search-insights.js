import { api, el, safeAddress, table, urlDetailHref } from './core.js';
import { download } from './tools.js';
import { t } from './locale.js';

const bdi = text => el('bdi', {}, text);
const button = (label, onclick) => el('button', { type: 'button', class: 'button', onclick }, t(label));
const control = (label, input) => el('label', { class: 'field' }, t(label), input);
const select = options => el('select', {}, options.map(([key, label]) => new Option(t(label), key)));
const note = text => el('p', { class: 'muted' }, t(text));
const percent = value => value == null ? '—' : (100 * value).toFixed(2) + '%';
const metrics = row => [row.impressions, row.clicks, percent(row.ctr), row.position.toFixed(2)];
const metricNames = ['Impressions', 'Clicks', 'CTR', 'Avg. position'];

export function queryRows(byQuery) {
  return Object.entries(byQuery).flatMap(([query, pages]) => Object.entries(pages)
    .filter(([, row]) => row.impressions > 0).map(([url, row]) => ({ query, url, ...row })))
    .sort((a, b) => b.impressions - a.impressions);
}

function results(label, columns, rows, cells) {
  const box = el('div', { class: 'stack' });
  function show(start) {
    const end = Math.min(start + 25, rows.length);
    const prev = button('Previous', () => show(start - 25));
    const next = button('Next', () => show(end));
    prev.disabled = !start;
    next.disabled = end === rows.length;
    box.replaceChildren(rows.length
      ? table(columns.map(name => t(name)), rows.slice(start, end).map(cells), { label: t(label) })
      : note('No matching results.'));
    if (rows.length > 25) box.append(el('div', { class: 'row' }, prev, (start + 1) + '–' + end + ' / ' + rows.length, next));
  }
  show(0);
  return box;
}

function opportunities(rows, page) {
  const number = (value, min, step) => el('input', { type: 'number', value, min, step, required: true });
  const from = number(4, 1, 'any');
  const to = number(15, 1, 'any');
  const minimum = number(100, 1, 1);
  const order = select([['desc', 'Most impressions'], ['asc', 'Fewest impressions']]);
  const output = el('div', { 'aria-live': 'polite' });
  function show() {
    if (![from, to, minimum].every(input => input.validity.valid) || from.valueAsNumber > to.valueAsNumber) {
      output.replaceChildren(note('Check the position range and minimum impressions.'));
      return;
    }
    const matches = rows.filter(r => r.position >= from.valueAsNumber && r.position <= to.valueAsNumber
      && r.impressions >= minimum.valueAsNumber);
    if (order.value === 'asc') matches.reverse();
    output.replaceChildren(results('Ranking opportunities', ['Query', 'Page', ...metricNames], matches,
      r => [bdi(r.query), page(r.url), ...metrics(r)]));
  }
  show();
  return el('div', { class: 'stack' }, el('div', { class: 'row', oninput: show },
    control('Position from', from), control('Position to', to), control('Minimum impressions', minimum), control('Sort by', order)), output);
}

const segmenter = new Intl.Segmenter(undefined, { granularity: 'word' });
function words(text) {
  return Array.from(segmenter.segment(text.normalize('NFC').toLowerCase()), part => part.isWordLike ? part.segment : '').filter(Boolean);
}

export function missingTerms(query, text) {
  const present = new Set(words(text));
  return [...new Set(words(query))].filter(word => !present.has(word));
}

export function contentEvidence(query, sample) {
  if (!sample?.body?.trim() || sample.bodyMethod !== 'visible-blocks') return null;
  const terms = new Set(words(query));
  const body = sample.body;
  const hits = [];
  const found = new Set();
  for (const { segment, index, isWordLike } of segmenter.segment(body)) {
    if (!isWordLike) continue;
    const token = segment.normalize('NFC').toLowerCase();
    if (terms.has(token)) {
      hits.push(index);
      found.add(token);
    }
  }
  const headings = sample.headings?.filter(heading => words(heading).some(word => terms.has(word))) ?? [];
  const absent = [...terms].filter(word => !found.has(word));
  // Prefer a short passage with several matching words.
  let start = 0;
  let best = 0;
  for (let i = 0, left = 0; i < hits.length; i++) {
    while (hits[i] - hits[left] > 160) left++;
    if (i - left + 1 > best) {
      best = i - left + 1;
      start = Math.max(0, hits[left] - 40);
    }
  }
  if (/[\uDC00-\uDFFF]/.test(body[start])) start--;
  const end = start + 240;
  const excerpt = (start ? '…' : '') + body.slice(start, /[\uDC00-\uDFFF]/.test(body[end]) ? end + 1 : end)
    + (body.length > end ? '…' : '');
  return { absent, headings, excerpt, hits: hits.length, limited: sample.bodyLimited !== false || sample.headingsLimited !== false || !sample.headings };
}

function contentCells(row, sample) {
  const evidence = contentEvidence(row.query, sample);
  if (!evidence) return [bdi(row.query), row.impressions, t('Text unavailable'), '—', '—'];
  const { absent, headings, excerpt, hits, limited } = evidence;
  return [bdi(row.query), row.impressions, el('div', {},
    limited && el('strong', {}, t('Partial sample')),
    el('div', {}, t('Word matches'), ' · ', hits),
    absent.length ? el('div', {}, t('Missing words'), ' · ', bdi(absent.join(' · '))) : hits <= 1 && t('Little coverage')),
    headings.length ? bdi(headings.slice(0, 3).join(' · ')) : t('No matching headings'), bdi(excerpt)];
}

function pageReview(rows, page, titles, context, inventoryUrl) {
  const pages = new Map();
  for (const row of rows) {
    if (!pages.has(row.url)) pages.set(row.url, []);
    pages.get(row.url).push(row);
  }
  const filter = el('input', { type: 'search', placeholder: t('Filter by URL'), 'aria-label': t('Filter by URL') });
  const list = el('div');
  const output = el('div', { class: 'stack' });
  async function review(url) {
    const title = titles[url];
    const back = button('Back', () => { list.hidden = false; output.replaceChildren(); filter.focus(); });
    const detail = el('div', { class: 'stack' });
    list.hidden = true;
    output.replaceChildren(back, page(url), el('strong', {}, bdi(title || t('Title unavailable'))), detail);
    back.focus();
    if (!context) {
      detail.append(note('Queries are ordered by impressions for this page. Check whether missing words reflect an intent worth including. Synonyms may already cover it.'),
        results('Title review', ['Query', 'Words absent from title', ...metricNames], pages.get(url), r =>
          [bdi(r.query), title ? bdi(missingTerms(r.query, title).join(' · ') || t('All terms present')) : '—', ...metrics(r)]));
      return;
    }
    const unavailable = note('No recorded text for this URL. Enable “Save text for content analysis” on a new crawl of authorized pages.');
    if (!context.architectureAvailable) return detail.append(unavailable);
    detail.append(note('Loading…'));
    try {
      const sample = await api(context.base + '/crawl?' + new URLSearchParams({ view: 'search-content', url: inventoryUrl(url) || url }));
      if (!sample.body?.trim() || sample.bodyMethod !== 'visible-blocks') return detail.replaceChildren(unavailable);
      detail.replaceChildren(note('Review exact word matches in the captured text and up to three matching headings. Check synonyms before expanding a page. With no matches, the excerpt shows the start.'),
        results('Content gaps', ['Query', 'Impressions', 'Coverage', 'Headings', 'Excerpt'], pages.get(url), r => contentCells(r, sample)));
    } catch (error) { detail.replaceChildren(el('p', { role: 'alert' }, error.message)); }
  }
  const matches = el('div');
  function show() {
    const term = filter.value.trim().toLowerCase();
    matches.replaceChildren(results('Landing pages', ['Page', 'Page title', 'Leading query', 'Impressions'],
      [...pages.keys()].filter(url => url.toLowerCase().includes(term)), url => [
        el('button', { type: 'button', class: 'button', onclick: () => review(url) }, bdi(url)),
        bdi(titles[url] || t('Title unavailable')), bdi(pages.get(url)[0].query), pages.get(url)[0].impressions]));
  }
  filter.oninput = show;
  list.append(filter, matches);
  show();
  return el('div', {}, list, output);
}

function band(position) {
  if (!(position >= 1)) return 'Unknown';
  if (position < 4) return '1–<4';
  if (position < 11) return '4–<11';
  return position < 21 ? '11–<21' : '21+';
}

const enough = (size, impressions) => size >= 3 && impressions >= 100;
export function ctrAnalysis(rows, terms, segment, search) {
  const groups = new Map();
  const matches = [];
  for (const row of rows) {
    const query = row.query.toLowerCase();
    if (segment !== 'all' && (!terms.length || terms.some(term => query.includes(term)) !== (segment === 'brand'))) continue;
    const key = band(row.position);
    if (!groups.has(key)) groups.set(key, { band: key, peers: 0, peerClicks: 0, peerImpressions: 0, samples: 0, clicks: 0, impressions: 0 });
    const group = groups.get(key);
    group.peers++;
    group.peerClicks += row.clicks;
    group.peerImpressions += row.impressions;
    if (!query.includes(search) && !row.url.toLowerCase().includes(search)) continue;
    group.samples++;
    group.clicks += row.clicks;
    group.impressions += row.impressions;
    matches.push(row);
  }
  const bands = [...groups.values()].filter(g => g.samples).sort((a, b) => (parseInt(a.band) || Infinity) - (parseInt(b.band) || Infinity));
  for (const g of bands) {
    g.ctr = g.clicks / g.impressions;
    g.baseline = g.band !== 'Unknown' && enough(g.peers, g.peerImpressions) ? g.peerClicks / g.peerImpressions : null;
    g.gap = g.baseline == null || g.impressions < 10 ? null : (g.ctr - g.baseline) * 100;
  }
  const details = matches.map(row => {
    const key = band(row.position);
    const group = groups.get(key);
    const peers = group.peers - 1;
    const peerImpressions = group.peerImpressions - row.impressions;
    const baseline = key !== 'Unknown' && enough(peers, peerImpressions)
      ? (group.peerClicks - row.clicks) / peerImpressions : null;
    const ctr = row.clicks / row.impressions;
    const gap = baseline == null || row.impressions < 10 ? null : (ctr - baseline) * 100;
    return { ...row, band: key, ctr, baseline, gap, peers, peerImpressions };
  });
  details.sort((a, b) => (a.gap ?? Infinity) - (b.gap ?? Infinity));
  return { bands, details };
}

function ctrReview(performance, rows, page) {
  const { devices, devicesTruncated, truncated } = performance.queries;
  const device = select([['all', 'All devices'], ...Object.keys(devices ?? {}).map(key => [key, key || 'Unknown'])]);
  device.disabled = !devices || !Object.keys(devices).length;
  const brand = el('input', { type: 'text', maxlength: 300, placeholder: 'Sonjoo, Sonjoo SEO' });
  const segment = select([['all', 'All queries'], ['brand', 'Branded'], ['other', 'Non-branded']]);
  const filter = el('input', { type: 'search', maxlength: 300 });
  const chart = el('div', { class: 'stack' });
  const details = el('div', { class: 'stack', tabindex: -1 });
  const bar = (value, label, max = 1) => value == null ? '—' :
    el('div', {}, label, el('meter', { min: 0, max, value, 'aria-hidden': 'true' }));
  const gap = value => value == null ? t('Insufficient data') : value.toFixed(2) + ' pp';
  function show() {
    const terms = brand.value.toLowerCase().split(/[,،]/).map(s => s.trim()).filter(Boolean);
    segment.disabled = !terms.length;
    if (!terms.length) segment.value = 'all';
    const all = device.value === 'all';
    const search = filter.value.trim().toLowerCase();
    const { bands, details: matches } = ctrAnalysis(all ? rows : queryRows(devices[device.value]), terms, segment.value, search);
    const maxClicks = Math.max(1, ...bands.map(g => g.clicks));
    const limited = all ? truncated : devicesTruncated;
    function drill(key) {
      const selected = matches.filter(row => !key || row.band === key);
      const save = button('Export selection', () => download('ctr.json', JSON.stringify({
        source: performance.source, truncated: limited, device: device.value, terms, segment: segment.value,
        brandMatch: 'case-insensitive substring', gapUnit: 'percentage points', search, band: key, bands: bands.filter(g => !key || g.band === key), rows: selected,
      })));
      details.replaceChildren(el('div', { class: 'row' }, key && button('All positions', () => drill('')), t(key), save),
        results('CTR by query', ['Query', 'Page', ...metricNames, 'Site CTR', 'Gap (pp)', 'Peers', 'Peer impressions'],
          selected, r => [bdi(r.query), page(r.url), ...metrics(r), percent(r.baseline), gap(r.gap), r.peers, r.peerImpressions]));
    }
    chart.replaceChildren(limited ? note('Results may be truncated at 20,000 rows.') : '',
      bands.length ? table(['Position', 'Samples', 'Impressions', 'Clicks', 'CTR', 'Site CTR', 'Gap (pp)', 'Peers', 'Peer impressions'].map(v => t(v)),
        bands.map(g => [button(g.band, () => { drill(g.band); details.focus(); }), g.samples, g.impressions,
          bar(g.clicks, g.clicks, maxClicks), bar(g.ctr, percent(g.ctr)), bar(g.baseline, percent(g.baseline)),
          gap(g.gap), g.peers, g.peerImpressions]), { label: t('CTR by position') }) : note('No matching results.'));
    drill('');
  }
  show();
  return el('div', { class: 'stack' },
    note('Brand terms match any comma-separated substring, ignoring case. Leave blank for all queries.'),
    el('div', { class: 'row', oninput: show }, control('Device', device), control('Brand terms', brand),
      control('Segment', segment), control('Filter by query or URL', filter)),
    device.disabled && note('Device data unavailable.'),
    note('Site CTR uses total clicks divided by impressions in the same position band, device and segment. Search and drill-down keep that baseline. Each detail excludes its own row.'),
    note('A gap needs 10 impressions and at least 3 peer rows with 100 combined impressions. Negative values mean fewer clicks than expected.'),
    chart, details);
}

export function compareQueries({ byQuery, comparison }) {
  const { totals, previousTotals, previousRows } = comparison;
  const keys = new Set([totals, previousTotals, byQuery, previousRows].flatMap(data => Object.keys(data)));
  const get = (data, name) => Object.hasOwn(data, name) ? data[name] : null;
  return Array.from(keys, query => {
    const before = get(previousTotals, query);
    const after = get(totals, query);
    const old = get(previousRows, query) ?? {};
    const current = get(byQuery, query) ?? {};
    const pages = Array.from(new Set([...Object.keys(old), ...Object.keys(current)]), url =>
      ({ url, before: old[url], after: current[url] }));
    const changes = pages.filter(p => p.before && p.after).map(p => p.after.clicks - p.before.clicks);
    const shift = changes.some(v => v < 0) && changes.some(v => v > 0);
    const delta = before && after ? after.clicks - before.clicks : null;
    return { query, before, after, pages, shift, delta };
  }).sort((a, b) => (a.delta ?? Infinity) - (b.delta ?? Infinity));
}

function periodReview(queries, page) {
  const { period, truncated } = queries.comparison;
  const comparisons = compareQueries(queries);
  const filter = el('input', { type: 'search' });
  const output = el('div');
  const columns = ['Clicks', 'Impressions', 'CTR', 'Avg. position'];
  function changes({ before, after }) {
    return ['clicks', 'impressions', 'ctr', 'position'].map(key => {
      const format = row => !row ? '—' : key === 'ctr' ? percent(row.ctr) : key === 'position' ? row.position.toFixed(2) : row[key];
      const delta = before && after && (key !== 'ctr' && key !== 'position' || before.impressions && after.impressions)
        ? (after[key] - before[key]) * (key === 'ctr' ? 100 : 1) : null;
      const value = row => row && !row.impressions && ['ctr', 'position'].includes(key) ? '—' : format(row);
      return el('div', {}, bdi(value(before) + ' → ' + value(after)), delta != null && el('div', {},
        bdi((delta > 0 ? '+' : '') + delta.toFixed(['clicks', 'impressions'].includes(key) ? 0 : 2) + (key === 'ctr' ? ' pp' : ''))));
    });
  }
  function show() {
    const term = filter.value.trim().toLowerCase();
    const matches = comparisons.filter(r => r.query.toLowerCase().includes(term));
    output.replaceChildren(results('Query changes', ['Query', 'Site clicks', ...columns], matches, r => [
      el('button', { type: 'button', class: 'button', onclick: () => {
        const back = button('Back', () => { filter.hidden = false; show(); filter.focus(); });
        filter.hidden = true;
        output.replaceChildren(el('div', { class: 'row' }, back, bdi(r.query)),
          results('Landing pages', ['Page', ...columns], r.pages, p => [page(p.url), ...changes(p)]));
        back.focus();
      } }, bdi(r.query)),
      el('div', {}, t(r.delta == null ? 'Missing period' : r.delta < 0 ? 'Site decline' : 'No click decline'),
        r.shift && el('div', {}, t('URL shift'))), ...changes(r)]));
  }
  filter.oninput = show;
  show();
  return el('div', { class: 'stack' }, el('strong', {}, t('Earlier period'), ' · ', bdi(period.start + ' – ' + period.end + ' PT')),
    note('Earlier → selected period. Compare equal durations. A dash means unavailable. A higher position number is worse.'),
    note('Site clicks use property totals. A URL shift means one measured page lost clicks while another gained. Select a query to compare pages.'),
    truncated && note('Results may be truncated at 20,000 rows.'), control('Query', filter), output);
}

function internalLinks(rows, page, target, context) {
  if (!context.architectureAvailable) return note('Choose a crawl with saved page text to find internal links.');
  const filter = el('input', { type: 'search', placeholder: t('Filter by query or URL'), 'aria-label': t('Filter by query or URL') });
  const matches = el('div');
  const list = el('div', { class: 'stack' }, note('Choose a query to find its exact wording on other indexable pages in this crawl.'), filter, matches);
  const detail = el('div', { class: 'stack' });
  async function find(row, trigger) {
    const back = button('Back', () => { detail.replaceChildren(); list.hidden = false; trigger.focus(); });
    const output = el('div', { class: 'stack', 'aria-live': 'polite' }, note('Loading…'));
    list.hidden = true;
    detail.replaceChildren(back, el('strong', {}, t('Query'), ' · ', bdi(row.query)),
      el('div', {}, t('Destination'), ' · ', page(row.url)), output);
    back.focus();
    try {
      const url = target(row.url) || row.url;
      const data = await api(context.base + '/crawl?' + new URLSearchParams({ view: 'search-links', url, phrase: row.query }));
      if (!data.eligible) return output.replaceChildren(note('This destination was not confirmed indexable in this crawl.'));
      if (!data.sampled) return output.replaceChildren(note('No other indexable pages with saved text. Enable “Save text for content analysis” on your next crawl.'));
      const entries = Object.entries(data.matches);
      const suggestions = entries.filter(([, item]) => !item.linked);
      const linked = entries.filter(([, item]) => item.linked);
      const passages = (label, items) => results(label, ['Source URL', 'Passage'], items, ([source, hit]) => [
        el('a', { href: urlDetailHref(source, 'search-console') }, bdi(source)),
        el('div', {}, el('bdi', {}, hit.before, el('mark', {}, hit.anchor), hit.after),
          hit.partial && el('div', { class: 'muted' }, t('Partial sample'))),
      ]);
      output.replaceChildren(note('This destination appeared for the highlighted phrase on Google. Link it where readers need more detail. Check the live page first.'),
        el('strong', {}, t('No link recorded'), ' · ', suggestions.length));
      if (data.truncated) output.append(note('Only the first 100 matching pages are shown.'));
      if (suggestions.length) output.append(passages('Link suggestions', suggestions));
      else output.append(note('No new link suggestions in the saved text.'));
      if (linked.length) output.append(el('details', {}, el('summary', {}, t('Already linked'), ' · ', linked.length),
        passages('Already linked', linked)));
    } catch (error) { output.replaceChildren(el('p', { role: 'alert' }, error.message)); }
  }
  function show() {
    const term = filter.value.trim().toLowerCase();
    matches.replaceChildren(results('Internal links', ['Query', 'Destination', 'Impressions'],
      rows.filter(r => r.query.toLowerCase().includes(term) || r.url.toLowerCase().includes(term)),
      r => [el('button', { type: 'button', class: 'button', onclick: event => find(r, event.currentTarget) }, bdi(r.query)),
        page(r.url), r.impressions]));
  }
  filter.oninput = show;
  show();
  return el('div', {}, list, detail);
}

export function searchInsights(performance, context) {
  const { byQuery, titles, truncated } = performance.queries;
  const rows = queryRows(byQuery);
  if (!rows.length && !performance.queries.comparison) return note('No query data for this period.');
  const matched = new Map();
  for (const [status, url, , , , raw] of performance.rows) {
    if (status === 'matched') matched.set(safeAddress(raw)?.split('#')[0], url);
    if (status === 'matched' || status === 'missing') matched.set(url, url);
  }
  const inventoryUrl = url => matched.get(url) || (titles[url] != null && url);
  function page(url) {
    const target = inventoryUrl(url);
    const href = target && (context.architectureAvailable ? urlDetailHref(target, 'search-console') : !context.result.run?.crawl && '#fix-queue');
    return href ? el('a', { href }, bdi(url)) : bdi(url);
  }
  const views = rows.length ? [
    ['Ranking opportunities', () => opportunities(rows, page)],
    ['Title review', () => pageReview(rows, page, titles)],
    ['CTR by position', () => ctrReview(performance, rows, page)],
    ['Content gaps', () => pageReview(rows, page, titles, context, inventoryUrl)],
    ['Internal links', () => internalLinks(rows, page, inventoryUrl, context)],
  ] : [];
  if (performance.queries.comparison) views.push(['Query changes', () => periodReview(performance.queries, page)]);
  const choice = select(views.map(([label], i) => [i, label]));
  const output = el('div');
  const panel = el('details', { class: 'google-insights' }, el('summary', {}, t('Query analysis')),
    note('Google may omit queries. Page totals are measured separately.'),
    truncated && note('Only the first 20,000 query and page pairs are included.'),
    control('Analysis', choice), output);
  function show() { output.replaceChildren(views[choice.selectedIndex][1]()); }
  panel.ontoggle = () => { if (panel.open && !output.childElementCount) show(); };
  choice.onchange = show;
  return panel;
}

// Grouped repairs can share pages across rules. Page totals come from the
// independent page report, never a sum of the more selective query rows.
export function repairExposure(performance, fixes) {
  const { rows, repairs, queries } = performance;
  const driving = new Map();
  const queriesLimited = queries?.truncated;
  for (const row of queryRows(queries?.byQuery ?? {})) {
    if (!driving.has(row.url)) driving.set(row.url, []);
    driving.get(row.url).push(row);
  }
  const scores = new Map();
  for (const fix of fixes) {
    if (fix.reviewState === 'needs-verification' || fix.targetScope === 'site') continue;
    const ids = new Set((fix.affectedRuleIds ?? [fix.ruleId]).flatMap(rule => repairs[rule] ?? []));
    const pages = Array.from(ids, id => rows[id]);
    scores.set(fix.ruleId, {
      pages, clicks: pages.reduce((n, r) => n + Number(r[6]), 0),
      impressions: pages.reduce((n, r) => n + Number(r[7]), 0),
    });
  }
  function detail(fix, metric) {
    const score = scores.get(fix.ruleId);
    if (!score) return null;
    const index = metric === 'clicks' ? 6 : 7;
    const pages = [...score.pages].sort((a, b) => b[index] - a[index]);
    const box = el('div', { class: 'stack google-insights' });
    function show() {
      box.replaceChildren(results('Matched pages', ['Page', 'Clicks', 'Impressions'], pages, row => {
        const queries = driving.get(safeAddress(row[5])?.split('#')[0]);
        const label = queries ? el('button', { type: 'button', class: 'button', onclick: () => {
          box.replaceChildren(button('Back', show), bdi(row[5]),
            queriesLimited ? note('Only the first 20,000 query and page pairs are included.') : '', results('Queries', ['Query', ...metricNames],
            queries, r => [bdi(r.query), ...metrics(r)]));
        } }, t('Queries')) : note('No query data for this period.');
        return [el('div', {}, bdi(row[1]), label), row[6], row[7]];
      }));
    }
    if (!pages.length) return null;
    show();
    return el('details', {}, el('summary', {}, t('Matched pages'), ' · ', pages.length, ' / ', fix.affectedUrls ?? '—',
      pages.length ? ' · ' + score.clicks + ' ' + t('Clicks') + ' · ' + score.impressions + ' ' + t('Impressions') : ''), box);
  }
  return { scores, detail };
}
