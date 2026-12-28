import { language, translated, t } from './locale.js';
export const classificationLabels = { issue: t('Issue'), warning: t('Warning'), opportunity: t('Opportunity') };

export async function api(path, options) {
  const response = await fetch(path, { cache: 'no-store', ...options });
  if (response.status === 204) return null;
  const data = await response.json();
  if (response.ok) {
    if (path === '/api/domains') document.dispatchEvent(new CustomEvent('sonjoo:projects', { detail: data }));
    return data;
  }
  const error = new Error(t(data.error?.message) ?? t('Request failed') + ' (HTTP ' + response.status + ').');
  error.status = response.status;
  error.code = data.error?.code;
  error.details = data.error?.details;
  throw error;
}

let info;
export function getInfo() {
  info ??= api('/api/info').catch((error) => {
    info = undefined;
    throw error;
  });
  return info;
}

export function el(tag, attributes = {}, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes ?? {})) {
    if (value == null || (value === false && !name.startsWith('aria-'))) continue;
    if (name.startsWith('on') && typeof value === 'function') element.addEventListener(name.slice(2).toLowerCase(), value);
    else if (name === 'dataset') Object.assign(element.dataset, value);
    else element.setAttribute(name, value === true && !name.startsWith('aria-') ? '' : value);
  }
  element.append(...children.flat(Infinity).filter((child) => child != null && child !== false));
  return element;
}

export async function startAudit(body, endpoint = '/api/runs', signal) {
  const { temporaryRunId } = await api('/api/runs/current');
  if (temporaryRunId) {
    const cancel = el('button', { type: 'button', onclick: () => dialog.close() }, t('Cancel'));
    const dialog = el('dialog', { class: 'panel deletion-dialog',
      'aria-labelledby': 'replace-title', 'aria-describedby': 'replace-description' },
      el('div', { class: 'stack' },
        el('h2', { id: 'replace-title' }, t('Replace the unsaved report?')),
        el('p', { id: 'replace-description' }, t('Starting this audit will replace your temporary report. Save or export it first if you need a copy.')),
        el('a', { href: reportHref(temporaryRunId, true), target: '_blank', rel: 'noopener', onclick: () => dialog.close() },
          t('Review or export report in a new tab')),
        el('div', { class: 'row deletion-dialog-actions' }, cancel,
          el('button', { type: 'button', class: 'danger', onclick: () => dialog.close('replace') }, t('Replace and run')))));
    document.querySelector('main').append(dialog);
    dialog.showModal();
    cancel.focus();
    await new Promise(resolve => { dialog.onclose = resolve; });
    dialog.remove();
    if (dialog.returnValue !== 'replace') return null;
  }
  return api(endpoint, {
    method: 'POST', signal, headers: { 'Content-Type': 'application/json', 'X-Sonjoo-Temporary': temporaryRunId ?? 'none' }, body,
  });
}

export function confirmDeletion(title, description, label, action) {
  const cancel = el('button', { type: 'button', onclick: () => dialog.close() }, t('Cancel'));
  const confirm = el('button', { type: 'button', class: 'danger' }, label);
  const error = el('p', { class: 'deletion-error', role: 'alert' });
  const dialog = el('dialog', { class: 'panel deletion-dialog',
    'aria-labelledby': 'delete-title', 'aria-describedby': 'delete-description' },
    el('div', { class: 'stack' }, el('h2', { id: 'delete-title' }, title),
      el('p', { id: 'delete-description' }, description + t(' This cannot be undone.')),
      error, el('div', { class: 'row deletion-dialog-actions' }, cancel, confirm)));
  dialog.onclose = () => dialog.remove();
  dialog.oncancel = event => { if (confirm.disabled) event.preventDefault(); };
  confirm.onclick = async () => {
    confirm.disabled = cancel.disabled = true;
    confirm.textContent = t('Deleting…');
    error.textContent = '';
    try {
      await action();
      dialog.close();
    } catch (failure) {
      error.textContent = failure.message || t('Could not delete the data. Try again.');
      confirm.disabled = cancel.disabled = false;
      confirm.textContent = label;
      cancel.focus();
    }
  };
  document.querySelector('main').append(dialog);
  dialog.showModal();
  cancel.focus();
}

export const iconPaths = {
  compose: 'M12 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-7 M9 15l1-4 9-9 3 3-9 9-4 1Z',
  folder: 'M3 5a1 1 0 0 1 1-1h5l3 3h8a1 1 0 0 1 1 1v11H3Z',
  bookmark: 'M6 4q0-2 2-2h8q2 0 2 2v17l-6-4-6 4Z',
  spark: 'M10 5q0 8 8 8-8 0-8 8 0-8-8-8 8 0 8-8ZM19 2v6m-3-3h6',

  summary: 'M3 4h7v7H3z M14 4h7v4h-7z M3 15h7v5H3z M14 12h7v8h-7z',
  panel: 'M3 4h18v16H3z M9 4v16',
  issues: 'M12 3 2 21h20Z M12 9v5m0 3v.2',
  compare: 'M4 7h15m-4-4 4 4-4 4m5 6H5m4-4-4 4 4 4',
  search: 'M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Zm-2 5 6 6',
  check: 'M3 12l6 6L21 5',
  overview: 'M3 10 12 3l9 7v11h-6v-7H9v7H3Z',
  help: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M9 9a3 3 0 1 1 4 3c-1 .4-1 1-1 2m0 3v.1',
  sites: 'M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20z M2 12h20 M12 2c3 3 4 6 4 10s-1 7-4 10c-3-3-4-6-4-10s1-7 4-10z',
  logs: 'M3 4h18v16H3z M7 15v-3 M12 15V8 M17 15v-5',
  reports: 'M6 3h8l4 4v14H6z M14 3v5h4 M9 12h6 M9 16h6',
  link: 'M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7L12 5 M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7L12 19',
  schedule: 'M4 5h16v16H4z M4 10h16 M8 3v4 M16 3v4 M8 14h3 M14 14h2 M8 17h3',
  activity: 'M2 12h4l3-7 4 14 3-7h6',
  settings: 'M4 6h7m4 0h5M4 12h3m4 0h9M4 18h10m4 0h2 M11 4h4v4h-4z M7 10h4v4H7z M14 16h4v4h-4z',
  book: 'M12 5c-2-2-5-2-9-1v15c4-1 7-1 9 1 2-2 5-2 9-1V4c-4-1-7-1-9 1z M12 5v15',
  code: 'm8 7-5 5 5 5 m8-10 5 5-5 5 m-2-13-4 16',
  heart: 'M12 20 4.5 13C-2 6 7 1 12 7c5-6 14-1 7.5 6z',
  plus: 'M5 12h14 M12 5v14',
  close: 'm6 6 12 12 M18 6 6 18',
  menu: 'M4 6h16 M4 12h16 M4 18h16',
  system: 'M3 4h18v13H3z M8 21h8 M12 17v4',
  sun: 'M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8z M12 2v2 M12 20v2 M2 12h2 M20 12h2 M5 5l1 1 M18 18l1 1 M19 5l-1 1 M6 18l-1 1',
  moon: 'M20 15a9 9 0 0 1-11-11 9 9 0 1 0 11 11z',
  arrow: 'M4 12h15 m-6-6 6 6-6 6',
  chevron: 'm9 6 6 6-6 6',
  chevronDown: 'm6 9 6 6 6-6',
  download: 'M12 3v12 m-5-5 5 5 5-5 M4 17v4h16v-4',
  clock: 'M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20z M12 6v6l4 2',
  'scope-single': 'M5 21 4.5 3.5Q10 2 15 3l4 5-.5 13Q12 22 5 21Z M15 3l-.5 6 4.5-1 M8 13l7-.6M8 17l5.5-.3',
  'scope-sitemap': 'M5 2h10l4 4v16H5Z M14 2v5h5 M10 10l-3 4 3 4 M14 10l3 4-3 4',
  'scope-crawl': 'M9 3l6.5-.5-.4 6-6 .2Z M12 9v4 M5 16v-2q7-2 14-1v2.5 M2 16l6-.3-.3 5.8-5.5-.1Z M16 16l6.3-.6-.3 6.1-5.9.4Z',
  'scope-list': 'M3.5 6h2m4 .2 11-.6 M3.5 12l2-.1m4 .3 10.5-.5 M3.5 18l2 .2m4-.2 11 .2',
};

export function icon(name, size = 20) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  if (name === 'arrow' || name === 'chevron' || name === 'panel') svg.classList.add('directional-icon');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('width', size);
  svg.setAttribute('height', size);
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.65');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('focusable', 'false');
  const path = document.createElementNS(svg.namespaceURI, 'path');
  path.setAttribute('d', iconPaths[name] ?? iconPaths.chevron);
  svg.append(path);
  return svg;
}

export function siteIdentity(value) {
  const host = safeAddress(value) ? new URL(value).hostname : value || '';
  const color = Array.from(host).reduce((sum, c) => (sum + c.codePointAt(0)) % 4, 0);
  return { color, initial: host.slice(0, 1).toUpperCase() };
}

export function siteMark(value) {
  const {color, initial} = siteIdentity(value);
  return el('span', { class: 'site-mark', 'aria-hidden': 'true', dataset: { color } }, initial);
}

export function pageHeader({ title, description, actions, breadcrumb }) {
  return el('header', { class: 'page-header' },
    el('div', { class: 'page-heading' }, breadcrumb,
      el('h1', {}, title), description && el('p', { class: 'page-description' }, description)),
    actions && el('div', { class: 'page-actions' }, actions));
}

export function emptyState(title, message, action) {
  return el('div', { class: 'empty-state' }, el('h2', {}, title), message && el('p', {}, message), action);
}

const dateFormat = new Intl.DateTimeFormat(translated ? language : undefined, { calendar: 'gregory', dateStyle: 'medium', timeStyle: 'short' });
export function formatDate(value) {
  return value && Number.isFinite(Date.parse(value)) ? dateFormat.format(new Date(value)) : '—';
}

export function auditStamp(auditId, value) {
  return el('span', { class: 'audit-stamp' },
    el('time', { datetime: value }, formatDate(value)),
    auditId && el('small', { dir: 'ltr', title: auditId }, '#' + auditId.split('-').at(-1)));
}

export function scoringModelLabel(version) {
  return Number.isInteger(version) && version > 0 ? t('Scoring model') + ' v' + version : 'Scoring model unrecorded';
}

export function scoreHeadlineWithheld(report) {
  return report?.scoreHeadlineAvailable === false;
}

export function provisionalScore(report) {
  const state = report?.scoreReliability?.state ?? report?.scoreState;
  return state === 'incomplete' || !state && report?.completionState === 'completed-with-gaps';
}

export function conservativeScoreBounds(report) {
  const { state, lowerBound, upperBound, blockedPages } = report?.scoreReliability ?? {};
  if (!provisionalScore(report) && !scoreHeadlineWithheld(report)
      && (state ?? report?.scoreState) !== 'unavailable') return null;
  if (![report.overallScoreExact, report.overallScore, report.score]
    .some((value) => Number.isFinite(value) && value >= 0 && value <= 100)
      && !(Number.isInteger(blockedPages) && blockedPages > 0)) return null;
  if (!Number.isFinite(lowerBound) || !Number.isFinite(upperBound)
      || lowerBound < 0 || lowerBound > upperBound || upperBound > 100) return null;
  let cents = Math.round(lowerBound * 100);
  if (cents / 100 > lowerBound) cents--;
  let upperCents = Math.round(upperBound * 100);
  if (upperCents / 100 < upperBound) upperCents++;
  return {
    lower: (cents / 100).toFixed(2),
    upper: (upperCents / 100).toFixed(2),
    uninformative: lowerBound === 0 && upperBound === 100,
  };
}

export function issueAction({ ruleId, status }) {
  if (status !== 'fail' && status !== 'warn') return null;
  switch (ruleId) {
    case 'core-viewport-present': return 'Add a mobile viewport tag';
    case 'links-broken-internal': return 'Fix broken internal links';
    case 'links-internal-present': return 'Add internal links';
    case 'links-invalid': return 'Fix invalid links';
    default: return null;
  }
}

export function issueAdvice({ ruleId, status }, recommendation) {
  if (ruleId === 'core-viewport-present' && status === 'fail') {
    return 'Set the viewport in the page’s <head>. Add or update a single <meta name="viewport" content="width=device-width, initial-scale=1"> tag.';
  }
  return /^Resolve the condition described in the evidence and rerun the .+ check\.$/.test(recommendation) ? null : recommendation;
}

export function repairName(fix) {
  const cause = fix.sharedCause?.kind ?? fix.relationship;
  if (fix.status === 'fail') {
    switch (fix.ruleId) {
      case 'cwv-fcp': return 'Make the first content appear sooner';
      case 'cwv-lcp': return 'Reduce the time to display the largest content';
      case 'core-title-present': return 'Add a missing page title';
      case 'js-rendered-title': return 'Add a title to the rendered page';
      case 'core-description-present': return 'Add a meta description';
      case 'links-localhost': return 'Replace links that point to localhost';
      case 'security-https-redirect': return 'Redirect HTTP requests to HTTPS';
      case 'content-duplicate-near': return 'Review near-duplicate content';
      case 'crawl-isolated-url': return 'Review isolated URLs';
      case 'security-https': return 'Serve the page over HTTPS';
      case 'images-alt-present': return 'Add missing image alternatives';
    }
  }
  if (cause === 'broken-resource') return 'Restore or replace a missing resource';
  if (cause === 'redirect-target') return 'Update references to a redirected URL';
  if (cause === 'broken-link-target') return 'Fix links to a broken page';
  if (fix.ruleId === 'core-title-unique' && fix.status === 'warn') return 'Give pages distinct titles';
  return issueAction(fix) || fix.ruleName || fix.ruleId;
}

const countFormat = new Intl.NumberFormat(translated ? language : undefined);
export const counted = (count, label) => Number.isFinite(count)
  ? `${countFormat.format(count)} ${t(label)}${translated || count === 1 ? '' : 's'}` : t('Count unavailable');

export function sharedTarget(fix) {
  const cause = fix?.sharedCause;
  return cause?.url && ['broken-link-target', 'broken-resource', 'redirect-target'].includes(cause.kind) ? cause : null;
}

export function destinationCounts(fix) {
  return ['broken-link-target', 'broken-resource'].includes(fix.sharedCause?.kind)
    ? { observed: 1, sampled: false } : fix.brokenDestinations;
}

export function affectedReach(fix, formatCount = counted) {
  const label = formatCount === counted ? t : text => text;
  if (fix.targetScope === 'site') {
    const affected = fix.affectedUrls == null ? label('Affected targets unknown') : formatCount(fix.affectedUrls, 'affected target');
    const checked = fix.checkedUrls == null ? label('URLs checked unknown') : formatCount(fix.checkedUrls, 'URL') + label(' checked');
    return `${label('Site-wide')} · ${affected} · ${checked}`;
  }
  const destinations = destinationCounts(fix);
  const pages = formatCount(fix.affectedUrls, sharedTarget(fix) || destinations ? 'referring page' : 'observed URL');
  if (!destinations) return pages;
  return formatCount(destinations.observed, 'broken destination') + (destinations.sampled ? label(' in sample') : '') + ' · ' + pages;
}

export function sharedDestination(fix) {
  const cause = sharedTarget(fix);
  const paths = fix.affectedUrlExamples?.slice(0, 3);
  if (!cause?.url || !paths?.length) return null;
  const path = value => safeAddress(value) ? new URL(value).pathname : value;
  const sources = el('div', { class: 'source-paths' }, paths.map(value =>
    el('span', { title: value }, icon('reports', 15), el('bdi', {}, path(value)))));
  return el('div', { class: 'link-map' }, sources,
    el('div', { class: 'link-target', title: cause.url },
      el('strong', {}, cause.finalUrl ? t('Redirect') : 'HTTP ' + cause.statusCode), el('bdi', {}, path(cause.url))),
    el('small', { class: 'muted' }, affectedReach(fix)));
}

export function boundLabel(report, bounds) {
  if (scoreHeadlineWithheld(report) || bounds.uninformative) return t('Insufficient evidence');
  return provisionalScore(report) ? t('Provisional') : t('Score unavailable');
}

export function historyScoreNote(report, compact = false) {
  const bounds = conservativeScoreBounds(report);
  const insufficient = scoreHeadlineWithheld(report) || bounds?.uninformative;
  if (insufficient) return t('Insufficient evidence');
  if (bounds) {
    if (compact) return provisionalScore(report)
      ? el('span', {}, el('bdi', { dir: 'ltr' }, `${bounds.lower} / 100`), t(' minimum'))
      : boundLabel(report, bounds);
    return `${boundLabel(report, bounds)} · ${t('Conservative lower bound')} ${bounds.lower} / 100`;
  }
  if (provisionalScore(report)) return t('Insufficient evidence');
  return null;
}

export function latestModelHistory(points) {
  const latest = points.at(-1);
  const boundary = points.findLastIndex((point) => differentScoringModel(point, latest)
    || point.scoreScopeComparable === false);
  return points.slice(boundary + 1);
}

export function differentScoringModel(first, second) {
  return (first?.scoringVersion ?? null) !== (second?.scoringVersion ?? null)
    || (first?.scoringMethod ?? null) !== (second?.scoringMethod ?? null);
}

export function safeAddress(value) {
  try {
    const url = new URL(value);
    if (['http:', 'https:'].includes(url.protocol) && !url.username && !url.password) return url.href;
  } catch {
    // Older reports may contain relative or malformed addresses.
  }
  return null;
}

export const crawlReachability = {
  reachable: t('Observed path from the starting URL'),
  'unreachable-linked': t('Linked, but no observed path from the starting URL'),
  'orphan-candidate': t('Orphan candidate'),
  excluded: t('Excluded from crawl or indexing'),
  unknown: t('Unknown from this audit'),
};

export function recordedCrawlDepth(row) {
  return Object.hasOwn(row, 'crawlDepth') ? row.crawlDepth : row.depth;
}

export function domainTrendPath(domain, limit) {
  // The trend endpoint accepts literal IPv6 hostnames in the path.
  const key = /^\[[a-f\d:.]+\]$/i.test(domain) ? domain : encodeURIComponent(domain);
  return `/api/domains/${key}/trend?limit=${limit}`;
}

export const reportHref = (id, retained = false) => `/${retained ? 'runs' : 'audits'}/${encodeURIComponent(id)}`;

export function siteArchitectureHref({ url, issue } = {}) {
  const query = new URLSearchParams();
  if (url) query.set('url', url);
  if (issue) query.set('issue', issue);
  return '#site-architecture' + (query.size ? '?' + query : '');
}

export function urlDetailHref(url, from, ruleId) {
  return '#crawl-url=' + encodeURIComponent(url) + (from ? '&from=' + encodeURIComponent(from) : '')
    + (ruleId ? '&rule=' + encodeURIComponent(ruleId) : '');
}

export function urlDetailRoute(fragment) {
  const raw = fragment.replace(/^#/, '');
  if (!raw.startsWith('crawl-url=')) return null;
  const [, encoded, source, ruleId] = /^crawl-url=(.+?)(?:&from=((?:fix|finding)-[a-z0-9-]+|validation-[a-zA-Z0-9_-]+|search-console|site-architecture(?:%3[fF][^&]+)?)(?:&rule=([a-z0-9-]+))?)?$/.exec(raw) ?? [];
  if (!encoded) return null;
  try {
    return { url: decodeURIComponent(encoded), from: source ? decodeURIComponent(source) : undefined, ruleId };
  } catch {
    return null;
  }
}

export function table(labels, rows, { label } = {}) {
  return el('div', { class: 'table-scroll', 'data-scroll-hint': t('Scroll for more columns →'), role: label ? 'region' : null, 'aria-label': label, tabindex: label ? 0 : null },
    el('table', {}, el('thead', {}, el('tr', {}, labels.map((name) => el('th', { scope: 'col' }, name)))),
      el('tbody', {}, rows.map((row) => el('tr', {}, row.map((field) => el('td', {}, field ?? '—')))))));
}

export function collectionDetails(evidence) {
  const samples = Object.entries(evidence.samples ?? {});
  const describe = value => typeof value === 'string' ? value : Object.entries(value ?? {})
    .map(([key, item]) => key.replace(/([A-Z])/g, ' $1').toLowerCase() + ' ' + (Array.isArray(item) ? item.join(' → ') : item)).join(' · ');
  return el('div', {},
    el('p', {}, [evidence.maxPages && `Page budget ${evidence.maxPages}`, evidence.stopReason?.replaceAll('-', ' '), evidence.httpStatus && `HTTP ${evidence.httpStatus}`].filter(Boolean).join(' · ')),
    ...(evidence.pacing ? [el('p', {}, `Latest pacing change · ${evidence.pacing.host} · ${evidence.pacing.state} · ${evidence.pacing.reason.replaceAll('-', ' ')} · Host concurrency ${evidence.pacing.hostConcurrency}`)] : []),
    ...(evidence.coverage ? [el('p', {}, describe(evidence.coverage))] : []),
    ...(evidence.nextAction ? [el('p', {}, evidence.nextAction)] : []),
    ...samples.map(([kind, sample]) => el('p', {}, [kind, sample.url, describe(sample.observed), sample.nextAction].filter(Boolean).join(' · '))));
}

export function savedSegments(key) {
  try {
    const entries = JSON.parse(localStorage.getItem(key));
    return Array.isArray(entries) ? entries.filter((entry) => typeof entry?.name === 'string' && typeof entry.query === 'string').slice(0, 50) : [];
  } catch { return []; }
}

export const indexabilityNames = {
  indexable: t('Indexable'),
  noindex: 'Noindex',
  'robots-blocked': t('Blocked by robots.txt'),
  'canonical-elsewhere': t('Canonical elsewhere'),
  redirect: t('Redirect'),
  'redirect-loop': t('Redirect loop'),
  'http-status': t('HTTP status'),
  'non-html': t('Non-HTML or empty'),
  'not-fetched': t('Not fetched'),
};

export const statusClasses = { '1xx': t('1xx Informational'), '2xx': t('2xx Success'), '3xx': t('3xx Redirect'), '4xx': t('4xx Client error'), '5xx': t('5xx Server error'), none: t('No page crawl status') };

export function chartPoints(history) {
  return latestModelHistory(history).filter(point => !historyScoreNote(point)
    && Number.isFinite(Date.parse(point.date)) && Number.isFinite(point.score));
}

export function scoreChart(points) {
  const view = el('div', { class: 'lib-history-plot' });
  const namespace = 'http://www.w3.org/2000/svg';
  const draw = (tag, attributes) => {
    const element = document.createElementNS(namespace, tag);
    for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
    return element;
  };
  const captions = points.map(point => t('{date} · {score} / 100', {
    date: formatDate(point.date), score: point.score,
  }));
  const axis = draw('svg', { viewBox: '0 0 640 160', role: 'img', preserveAspectRatio: 'none',
    'aria-label': t('Audit score over time on a scale from 0 to 100. {points}', { points: captions.join(' · ') }) });
  const span = 626;
  const firstTime = Date.parse(points[0].date);
  const duration = Date.parse(points.at(-1).date) - firstTime;
  const coordinates = points.map((point, index) => ({
    x: points.length === 1 ? 320 : 7 + (duration > 0 ? (Date.parse(point.date) - firstTime) / duration : index / (points.length - 1)) * span,
    y: 138 - Math.min(100, Math.max(0, point.score)) * 1.24,
  }));
  for (const value of [100, 50, 0]) {
    const y = 138 - value * 1.24;
    axis.append(draw('line', { x1: 7, x2: 633, y1: y, y2: y, class: 'lib-grid-line' }));
  }
  if (coordinates.length > 1) {
    axis.append(draw('polyline', { points: coordinates.map(({ x, y }) => x + ',' + y).join(' '), class: 'lib-chart-line' }));
  }
  coordinates.forEach(({ x, y }, i) => {
    const point = draw('circle', { cx: x, cy: y, r: coordinates.length > 40 ? 2 : 4, class: 'lib-chart-point' });
    const label = draw('title', {});
    label.textContent = captions[i];
    point.append(label);
    axis.append(point);
  });
  const labels = el('div', { class: 'lib-chart-labels', 'aria-hidden': 'true' }, el('span', {}, '100'), el('span', {}, '50'), el('span', {}, '0'));
  const times = el('div', { class: 'lib-chart-times', dir: 'ltr' }, el('span', { dir: 'auto' }, formatDate(points[0].date)),
    points.length > 1 && el('span', { dir: 'auto' }, formatDate(points.at(-1).date)));
  view.append(el('div', { class: 'lib-chart-axes', dir: 'ltr' }, labels, axis), times,
    points.length > 1 && el('p', { class: 'muted lib-meta' },
      t('Each point is a saved audit. Check scope and measurement settings before comparing scores.')));
  return view;
}
