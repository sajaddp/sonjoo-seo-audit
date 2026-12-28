import { mount } from 'svelte';
import LatestAudit from '../studio/src/start/LatestAudit.svelte';
import { isolateLtr, t } from './locale.js';
import { checklist } from './tools.js';
import { replayButton } from './replay.js';
import { api, auditStamp, conservativeScoreBounds, counted, differentScoringModel, domainTrendPath, el, emptyState, formatDate, historyScoreNote, icon, chartPoints, pageHeader, reportHref, safeAddress, scoreChart, scoreHeadlineWithheld, scoringModelLabel, siteMark } from './core.js';
import { subscribeRun } from './live.js';
import { loadCrawlProfiles, profileHref, profileLabel, renderCrawlProfiles } from './profiles.js';

const PAGE_SIZE = 25;
const SOURCES = { cli: 'CLI', dashboard: t('Dashboard'), schedule: t('Scheduled'), mcp: 'MCP', validation: t('Fix validation') };
const OUTCOMES = {
  running: t('Running'), completed: t('Completed'), failed: t('Failed'), cancelled: t('Cancelled'),
  interrupted: t('Interrupted'), missed: t('Missed'),
};
const json = { 'Content-Type': 'application/json' };

function pathFor(path, filters = {}) {
  const search = new URLSearchParams(Object.entries(filters).filter(([, value]) => value));
  return search.size ? `${path}?${search}` : path;
}

function localLink(href, name, className = '', attributes = {}) {
  return el('a', { href, class: className, ...attributes }, name);
}

function websiteOrigin(value) {
  const url = safeAddress(value);
  return url ? new URL(url).origin : undefined;
}

function date(value) {
  return value && Number.isFinite(Date.parse(value))
    ? el('time', { datetime: value }, formatDate(value))
    : '—';
}

function magnitude(value) {
  return Number.isFinite(value) ? `${value > 0 ? '+' : value < 0 ? '−' : ''}${Math.abs(value)}` : '—';
}

function pill(label, tone) {
  return el('span', { class: 'pill lib-pill', 'data-tone': tone || 'neutral' }, label);
}

function score(value) {
  return Number.isFinite(value)
    ? el('span', { class: 'lib-score' }, el('strong', {}, value), el('small', {}, ' / 100'))
    : t('No score');
}

function labeled(name, control) {
  return el('label', { class: 'field lib-field' }, el('span', { class: 'label' }, name), control);
}

function options(label, values, selected) {
  const select = el('select', { 'aria-label': label });
  for (const [value, text] of values) select.add(new Option(text, value));
  select.value = values.some(([value]) => value === selected) ? selected : values[0][0];
  return select;
}

function loading(message) {
  return el('p', { class: 'lib-state muted', role: 'status' }, message);
}

function errorPanel(title, error, retry) {
  return el('div', { class: 'lib-state lib-state-error' },
    el('p', { role: 'alert' }, el('strong', {}, title), error?.message ? ` ${error.message}` : ''),
    el('button', { type: 'button', class: 'button', onClick: retry }, t('Try again')));
}

function gridTable(label, labels, rows, className = '') {
  const heads = labels.map(([title, className]) => el('th', { scope: 'col', class: className || '' }, title));
  const body = rows.map((row) => el('tr', {}, ...row.map((cell, index) => el('td', { class: labels[index][1] || '' }, cell))));
  return el('div', { class: 'table-scroll lib-table-wrap', role: 'region', 'aria-label': t('{label} scroll area', { label }), tabindex: '0' },
    el('table', { class: ('lib-table ' + className).trim(), 'aria-label': label },
      el('thead', {}, el('tr', {}, ...heads)), el('tbody', {}, ...body)));
}

function siteName(domain, detail) {
  return el('div', { class: 'lib-identity' },
    siteMark(domain),
    el('div', {}, localLink(pathFor('/sites', { domain }), domain, 'lib-strong-link'), detail));
}

function scheduleState(schedule) {
  if (!schedule) return pill(t('Unscheduled'));
  return schedule.enabled ? pill(schedule.monitorMinutes ? schedule.monitorMinutes + ' min' : schedule.intervalHours === 24 ? t('Daily') : t('Weekly'), 'positive') : pill(t('Paused'), 'warning');
}

function pointChange(value) {
  return t(Math.abs(value) === 1 ? '{value} point' : '{value} points', { value: isolateLtr(magnitude(value)) });
}

function sparkline(values) {
  if (!Array.isArray(values) || values.length < 2 || !values.every(Number.isFinite)) return null;
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 92 30');
  svg.setAttribute('class', 'site-trend');
  svg.setAttribute('role', 'img');
  svg.setAttribute('aria-label', t('Recent scores, oldest first: {scores}', { scores: isolateLtr(values.join(', ')) }));
  const line = document.createElementNS(svg.namespaceURI, 'polyline');
  line.setAttribute('points', values.map((value, i) => (1 + 90 * i / (values.length - 1)) + ',' + (29 - value * .28)).join(' '));
  svg.append(line);
  return svg;
}

function siteRows(domains, schedules) {
  return domains.map(({ domain, latest, auditCount, scoreDelta, scoringModelChanged, sparkline: scores }) => {
    const report = latest?.auditId ? reportHref(latest.auditId) : null;
    let delta = el('span', { class: 'muted' }, t('No comparison'));
    if (report && scoringModelChanged) {
      delta = localLink(report + '#audit-comparison', t('Scoring model changed'), 'lib-subtle-link');
    } else if (report && Number.isFinite(scoreDelta)) {
      const change = pointChange(scoreDelta);
      delta = localLink(report + '#audit-comparison', change, 'lib-subtle-link',
        { 'aria-label': t('{change}. Compare audit scope for {domain}.', { change, domain: isolateLtr(domain) }) });
    }
    const target = safeAddress(latest?.startUrl);
    const monitored = schedules?.get(websiteOrigin(target));
    const monitoring = schedules ? scheduleState(monitored) : null;
    const schedule = monitoring ? localLink(pathFor('/schedules', { domain }), monitoring, 'lib-state-link',
      { 'aria-label': t('{state}, monitoring for {domain}.', { state: monitoring.textContent, domain: isolateLtr(domain) }) }) : null;
    const newAudit = target ? localLink(pathFor('/run', { url: String(target) }), t('New audit'), 'button lib-small-button',
      { 'aria-label': t('{action} for {url}', { action: t('New audit'), url: isolateLtr(domain) }) }) : null;
    const manageProfiles = target ? localLink(profileHref(target), t('Crawl profiles'), 'lib-subtle-link',
      { 'aria-label': t('{action} for {url}', { action: t('Crawl profiles'), url: isolateLtr(domain) }) }) : null;
    const latestScore = report ? localLink(report, [
      historyScoreNote(latest, true) ?? score(latest.overallScore),
      el('span', { class: 'sr-only' }, ', ' + t('latest report for {domain}', { domain: isolateLtr(domain) })),
    ], 'lib-score-link') : '—';
    return [
      siteName(domain, [
        el('div', { class: 'lib-meta' }, t('Last audited '), date(latest?.startedAt)),
        manageProfiles,
        el('div', { class: 'lib-site-compact' }, el('small', { class: 'lib-meta' }, counted(auditCount, 'report')),
          schedule?.cloneNode(true), newAudit?.cloneNode(true)),
      ]),
      el('div', {}, latestScore, latest && el('span', { class: 'lib-meta' }, scoringModelLabel(latest.scoringVersion)),
        el('div', { class: 'lib-site-compact lib-site-difference' }, delta.cloneNode(true))),
      el('div', {}, delta, sparkline(scores)),
      localLink(pathFor('/history', { domain }), auditCount, 'lib-number', { 'aria-label': t('{action} for {url}', { action: counted(auditCount, 'audit'), url: isolateLtr(domain) }) }),
      el('div', {}, schedule ?? '—', target && el('small', { class: 'lib-meta' }, websiteOrigin(target))),
      newAudit ?? '—',
    ];
  });
}

function siteMenu(domain, active, origin) {
  const links = [
    [t('Overview'), 'overview', pathFor('/sites', { domain })],
    [t('Audit history'), 'reports', pathFor('/history', { domain })],
    [t('Schedules'), 'schedule', pathFor('/schedules', { domain })],
    [t('Crawl profiles'), 'settings', profileHref(origin || '')],
  ];
  const link = document.getElementById('project-link');
  link.href = links[0][2];
  link.textContent = domain;
  const nav = el('nav', { class: 'context-nav site-nav', 'aria-label': t('Site sections'), 'data-heading': t('Site') },
    links.map(([name, symbol, href]) => localLink(href, [icon(symbol, 17), name], '',
      { title: name, 'aria-current': active === name ? 'page' : null })));
  document.getElementById('section-nav').replaceChildren(nav);
}

async function siteSchedule(host, domain) {
  try {
    const schedules = (await api('/api/schedules')).filter(item => item.domain === domain);
    if (!schedules.length) {
      host.textContent = t('No audits scheduled');
      return;
    }
    const next = schedules.filter(item => item.enabled && Number.isFinite(Date.parse(item.nextAt)))
      .sort((a, b) => Date.parse(a.nextAt) - Date.parse(b.nextAt))[0];
    const active = schedules.filter(item => item.enabled).length;
    const first = next ?? schedules.find(item => item.enabled) ?? schedules[0];
    host.replaceChildren(el('strong', {}, next ? 'Next audit ' : active ? 'Next audit time unavailable' : 'Audits paused'),
      next && date(next.nextAt), ' · ', first.monitorMinutes ? first.monitorMinutes + ' min' : first.intervalHours === 24 ? t('Daily') : t('Weekly'),
      schedules.length > 1 ? ` · ${active} active · ${schedules.length - active} paused` : active ? ' · Active' : '');
  } catch {
    host.textContent = 'Could not load the audit schedule.';
  }
}

async function siteOverview(main, domain) {
  const body = el('div', {}, loading('Loading site…'));
  const title = pageHeader({ title: domain, description: t('Site overview'),
    actions: localLink('/sites', t('All sites'), 'button') });
  main.replaceChildren(title, body);
  try {
    const domains = await api('/api/domains');
    const site = domains.find(row => row.domain === domain);
    if (!site?.latest) {
      body.replaceChildren(emptyState('Site unavailable', 'No completed audits for this domain.', localLink('/sites', t('All sites'))));
      return;
    }
    const { latest, auditCount } = site;
    const origin = websiteOrigin(latest.startUrl);
    siteMenu(domain, t('Overview'), origin);
    const report = reportHref(latest.auditId);
    const snapshot = el('div');
    const schedule = el('span', { class: 'lib-meta', role: 'status' }, 'Checking schedule…');
    const trend = el('div');
    const actions = title.querySelector('.page-actions');
    if (origin) actions.append(localLink(pathFor('/run', { url: origin }), t('New audit'), 'button primary'));
    const explore = [
      [t('Issues'), 'issues', '#fix-queue'], [t('All checks'), 'check', '#report-findings'],
      ...(latest.hasCrawlInventory ? [[t('Pages'), 'book', '#crawl-explorer'], [t('Architecture'), 'scope-crawl', '#site-architecture']] : []),
      [t('Search Console'), 'search', '#search-console'],
    ];
    body.replaceChildren(el('section', { class: 'project-latest' },
      el('header', { class: 'lib-panel-head' },
        el('div', {}, el('h2', {}, t('Latest audit')), el('span', { class: 'lib-meta' }, date(latest.startedAt), ' · ', counted(latest.pagesAudited, 'page'))),
        localLink(report, t('Open report'), 'button')),
      el('bdi', { dir: 'ltr', class: 'project-url' }, latest.startUrl || domain),
      el('div', { class: 'project-tools' }, explore.map(([label, symbol, hash]) =>
        localLink(report + hash, [icon(symbol, 17), label], 'project-tool')))),
    snapshot,
    el('section', { class: 'lib-trend' },
      el('div', { class: 'lib-panel-head' }, el('h2', {}, t('Score history')),
        localLink(pathFor('/history', { domain }), counted(auditCount, 'audit'))), trend),
    el('div', { class: 'lib-panel-head' }, schedule,
      localLink(pathFor('/schedules', { domain }), t('Manage schedules'), 'button')),
    checklist(domain),
    el('div', { class: 'project-settings' },
      localLink(profileHref(origin || ''), t('Crawl profiles'), 'button'),
      localLink('/logs', t('Open log projects'), 'button'),
      el('span', { class: 'muted' }, t('Log projects can include multiple sites.'))));
    siteSchedule(schedule, domain);
    mount(LatestAudit, { target: snapshot, props: { audit: latest } });
    await loadTrend(domain, trend);
  } catch (error) {
    body.replaceChildren(errorPanel('Could not load site.', error, () => siteOverview(main, domain)));
  }
}

export async function renderSites(main, { url }) {
  if (url.hash === '#crawl-profiles' || url.searchParams.has('profileSite')) {
    main.append(pageHeader({ title: t('Sites'), actions: localLink('/sites', t('All sites'), 'button') }),
      renderCrawlProfiles(url.searchParams.get('profileSite') || '', site => {
        const { hostname, origin } = new URL(site);
        siteMenu(hostname, t('Crawl profiles'), origin);
      }));
    return;
  }
  const domain = url.searchParams.get('domain');
  if (domain) {
    main.classList.add('studio-overview');
    return siteOverview(main, domain);
  }
  main.classList.add('studio-library');
  const search = el('input', { type: 'search', placeholder: t('Search domains'), value: url.searchParams.get('q') || '', 'aria-label': t('Search domains') });
  const order = options(t('Sort sites'), [['recent', t('Most recent')], ['domain', t('Domain A–Z')], ['score', t('Lowest score')], ['change', t('Lowest score difference')]], url.searchParams.get('sort'));
  const filter = options(t('Schedule state'), [['', t('All schedules')], ['active', t('Active')], ['paused', t('Paused')], ['none', t('Unscheduled')]], url.searchParams.get('state'));
  const controls = el('div', { class: 'lib-toolbar' }, labeled(t('Search domains'), search), labeled(t('Sort sites'), order), labeled(t('Schedule state'), filter));
  const summary = el('dl', { class: 'lib-summary', 'aria-label': t('Portfolio totals'), hidden: true });
  const tableSlot = el('div', { class: 'lib-content-slot', 'aria-busy': 'true' }, loading('Loading audited sites…'));
  const state = el('p', { role: 'status', class: 'lib-results-count muted' });
  const scheduleStatus = el('div');
  main.append(pageHeader({ title: t('Sites'),
    actions: [localLink('/sites?profileSite=#crawl-profiles', t('Manage crawl profiles'), 'button'), localLink('/run', t('Audit a site'), 'button primary')] }), summary,
  el('section', { class: 'panel lib-panel', 'aria-labelledby': 'portfolio-title' },
    el('div', { class: 'lib-panel-head' }, el('h2', { id: 'portfolio-title' }, t('Site portfolio')), state),
    controls, scheduleStatus, tableSlot));

  let domains;
  let schedules;
  let visible = PAGE_SIZE;
  function update() {
    if (!domains) return;
    const query = search.value.trim().toLocaleLowerCase();
    const sorters = {
      domain: (a, b) => a.domain.localeCompare(b.domain),
      score: (a, b) => (scoreHeadlineWithheld(a.latest) ? Infinity : a.latest?.overallScore ?? Infinity)
        - (scoreHeadlineWithheld(b.latest) ? Infinity : b.latest?.overallScore ?? Infinity),
      change: (a, b) => (a.scoreDelta ?? Infinity) - (b.scoreDelta ?? Infinity),
    };
    const matching = domains.filter(({ domain, latest }) => {
      const schedule = schedules?.get(websiteOrigin(latest?.startUrl));
      return domain.toLocaleLowerCase().includes(query) && (!schedules || !filter.value
        || (filter.value === 'active' && schedule?.enabled) || (filter.value === 'paused' && schedule && !schedule.enabled)
        || (filter.value === 'none' && !schedule));
    });
    if (sorters[order.value]) matching.sort(sorters[order.value]);
    state.textContent = t(domains.length === 1 ? '{shown} of {total} site' : '{shown} of {total} sites',
      { shown: matching.length, total: domains.length });
    if (!domains.length) {
      tableSlot.replaceChildren(emptyState('No audited sites yet', 'Run an audit and save its report to add a domain to this portfolio.',
        localLink('/run', 'Start an audit', 'button primary')));
    } else if (!matching.length) {
      tableSlot.replaceChildren(emptyState('No sites match these filters', 'Try another domain or clear the monitoring filter.',
        el('button', { class: 'button', type: 'button', onClick: () => { search.value = ''; filter.value = ''; applyFilters(); search.focus(); } }, t('Clear filters'))));
    } else {
      const notice = matching.some(({ scoreDelta }) => Number.isFinite(scoreDelta))
        ? el('p', { class: 'lib-comparison-note muted' }, 'Check audit scope and settings before interpreting score differences.')
        : null;
      const grid = gridTable(t('Site portfolio'), [[t('Domain'), 'lib-primary-cell'], [t('Latest score'), 'lib-nowrap'],
        [t('Score difference')], [t('Reports')], [t('Schedule')], [t('Action'), 'lib-end']], siteRows(matching.slice(0, visible), schedules), 'lib-sites-table');
      tableSlot.replaceChildren(...[notice, grid].filter(Boolean));
      if (matching.length > visible) {
        tableSlot.append(el('button', { type: 'button', class: 'lib-more', onClick: () => {
          const first = visible;
          visible += PAGE_SIZE;
          update();
          tableSlot.querySelectorAll('.lib-identity .lib-strong-link')[first]?.focus();
        } }, 'Show more sites'));
      }
    }
  }

  function applyFilters() {
    visible = PAGE_SIZE;
    const next = pathFor('/sites', { q: search.value.trim(), sort: order.value === 'recent' ? '' : order.value,
      state: filter.value }) + location.hash;
    window.history.replaceState(null, '', next);
    update();
  }
  search.addEventListener('input', applyFilters);
  order.addEventListener('change', applyFilters);
  filter.addEventListener('change', applyFilters);
  async function load() {
    for (const control of [search, order, filter]) control.disabled = true;
    tableSlot.setAttribute('aria-busy', 'true');
    tableSlot.replaceChildren(loading('Loading audited sites…'));
    const [portfolio, monitoring] = await Promise.allSettled([api('/api/domains'), api('/api/schedules')]);
    tableSlot.setAttribute('aria-busy', 'false');
    if (portfolio.status === 'rejected') {
      tableSlot.replaceChildren(errorPanel(t('Could not load sites.'), portfolio.reason, load));
      return;
    }
    domains = portfolio.value;
    schedules = monitoring.status === 'fulfilled' ? new Map(monitoring.value
      .map((schedule) => [schedule.origin || websiteOrigin(schedule.url), schedule]).filter(([origin]) => origin)) : null;
    scheduleStatus.replaceChildren(...(schedules ? [] : [errorPanel('Could not load monitoring states.', monitoring.reason, load)]));
    const total = domains.reduce((sum, item) => sum + item.auditCount, 0);
    const active = schedules ? [...schedules.values()].filter(({ enabled }) => enabled).length : '—';
    for (const control of [search, order]) control.disabled = false;
    filter.disabled = !schedules;
    summary.replaceChildren(...[[t('Audited domains'), domains.length], [t('Audits excluding validations'), total], [t('Active schedules'), active]].map(([label, value]) =>
      el('div', {}, el('dt', {}, label), el('dd', {}, value))));
    summary.hidden = !domains.length;
    update();
  }
  await load();
}

function reportRows(reports) {
  return reports.map((row) => {
    const pages = Number.isFinite(row.pagesAudited) ? counted(row.pagesAudited, 'page') : 'Unknown page count';
    const failures = row.failedCount == null ? 'Failures unknown' : counted(row.failedCount, 'failure');
    const warnings = row.warningCount == null ? 'Warnings unknown' : counted(row.warningCount, 'warning');
    const source = SOURCES[row.source] || row.source || t('Unknown');
    const href = reportHref(row.auditId) + (row.source === 'validation' ? '#fix-validation' : '');
    return [
      el('div', { class: 'lib-identity lib-report-identity' }, el('span', { class: 'lib-site-icon', 'aria-hidden': 'true' }, icon('reports', 17)),
        el('div', {}, localLink(href, row.startUrl || row.domain || row.auditId, 'lib-strong-link'),
          row.hasCaptures && replayButton('/api' + reportHref(row.auditId) + '/captures'),
          row.projectName && row.projectName !== 'default' && el('div', { class: 'lib-meta' }, row.projectName),
          el('div', { class: 'lib-meta lib-archive-compact' }, `${pages} · ${source}`,
            el('div', {}, `${t('Scored checks')} · ${failures}, ${warnings}`)))),
      auditStamp(row.auditId, row.startedAt),
      row.source === 'validation' ? el('span', { class: 'muted', title: 'The result covers the selected checks.' }, 'Scoped')
        : el('div', {}, historyScoreNote(row, true) ?? score(row.overallScore),
          el('span', { class: 'lib-meta' }, scoringModelLabel(row.scoringVersion))),
      Number.isFinite(row.pagesAudited) ? el('span', { class: 'lib-number' }, row.pagesAudited) : '—',
      el('div', { class: 'lib-rule-counts' },
        pill(failures, row.failedCount ? 'negative' : 'neutral'),
        pill(warnings, row.warningCount ? 'warning' : 'neutral')),
      pill(source, row.source === 'schedule' ? 'positive' : 'neutral'),
    ];
  });
}

async function loadTrend(domain, trend) {
  trend.setAttribute('aria-busy', 'true');
  trend.replaceChildren(loading(t('Loading score history…')));
  try {
    const recorded = await api(domainTrendPath(domain, 100));
    if (!recorded.length) {
      trend.replaceChildren(el('p', { class: 'lib-state muted' }, t('No completed audits with a recorded score.')));
      return;
    }
    const latest = recorded.at(-1);
    const previous = recorded.at(-2);
    const points = chartPoints(recorded);
    const modelChanged = previous && differentScoringModel(previous, latest);
    let difference;
    if (previous && !modelChanged && chartPoints([previous, latest]).length === 2) {
      const comparison = await api(`/api${reportHref(latest.auditId)}/compare?` + new URLSearchParams({ against: previous.auditId }))
        .catch(() => null);
      difference = comparison?.scoreDelta;
    }
    const detail = previous || !trend.closest('.studio-overview') ? el('div', { class: 'lib-trend-details' },
      el('div', {}, el('span', { class: 'lib-meta' }, t('Latest audit')), historyScoreNote(latest, true) ?? score(latest.score),
        el('span', { class: 'lib-meta' }, scoringModelLabel(latest.scoringVersion))),
      Number.isFinite(difference) && el('div', {}, el('span', { class: 'lib-meta' }, t('Difference from previous audit')),
        el('strong', {}, pointChange(difference))),
      modelChanged && el('p', { class: 'muted' }, t('Scoring model changed since the previous audit.')),
      previous ? localLink(`${reportHref(latest.auditId)}#audit-comparison`, t('Compare last two audits'), 'button lib-small-button') :
        localLink(reportHref(latest.auditId), t('Open latest report'), 'button lib-small-button')) : '';
    const records = recorded.filter((point) => Number.isFinite(point.score) || conservativeScoreBounds(point)).reverse().map((point) => [
      localLink(reportHref(point.auditId), auditStamp(point.auditId, point.date), 'lib-strong-link'), historyScoreNote(point, true) ?? score(point.score),
      scoringModelLabel(point.scoringVersion),
      point.engineVersion || '—',
    ]);
    trend.replaceChildren(detail, points.length ? scoreChart(points)
      : el('p', { class: 'lib-state muted' }, t('No comparable scores available to plot.')));
    if (records.length) {
      trend.append(el('details', { class: 'lib-history-detail' }, el('summary', {},
        t(records.length === 1 ? 'View {count} recorded score' : 'View {count} recorded scores', { count: records.length })),
        gridTable(t('Recorded scores'), [[t('Date and time')], [t('Score')], [t('Scoring model')], [t('Engine version')]], records)));
    }
  } catch (error) {
    trend.replaceChildren(errorPanel(t('Could not load score history.'), error, () => loadTrend(domain, trend)));
  } finally {
    trend.setAttribute('aria-busy', 'false');
  }
}

export async function renderLibrary(main, { url }) {
  main.classList.add('studio-library');
  const domain = url.searchParams.get('domain') || '';
  const number = Number(url.searchParams.get('page'));
  const page = Number.isSafeInteger(number) && number >= 1 && number <= 40000 ? number : 1;
  const picker = options(t('Domain'), [['', t('All domains')], ...(domain ? [[domain, domain]] : [])], domain);
  const range = el('p', { class: 'lib-results-count muted', role: 'status' });
  const archive = el('div', { 'aria-busy': 'true' }, loading('Loading saved audits…'));
  const trend = el('div', {}, loading(t('Loading score history…')));
  const domainRetry = el('div');
  const filter = el('div', { class: 'lib-toolbar' }, labeled(t('Domain'), picker),
    domain ? localLink(pathFor('/schedules', { domain }), t('Schedules for this domain'), 'button lib-small-button') : null);
  main.append(pageHeader({ title: t('Reports'), description: domain ? t('Saved reports and score history for {domain}.', { domain: isolateLtr(domain) }) : t('Find saved audits and follow how results change over time.'),
    actions: localLink('/run', t('New audit'), 'button primary') }));
  if (domain) main.append(el('section', { class: 'panel lib-panel lib-trend', 'aria-labelledby': 'history-trend-title' },
    el('div', { class: 'lib-panel-head' }, el('h2', { id: 'history-trend-title' }, t('Score history')),
      localLink(pathFor('/history'), t('All audit reports'), 'lib-subtle-link')), trend));
  main.append(el('section', { class: 'panel lib-panel', 'aria-labelledby': 'saved-audits-title' },
    el('div', { class: 'lib-panel-head' }, el('h2', { id: 'saved-audits-title' }, t('Saved audits')), range), filter, domainRetry, archive));

  picker.addEventListener('change', () => location.assign(pathFor('/history', { domain: picker.value })));
  async function loadDomains() {
    picker.disabled = true;
    try {
      const domains = await api('/api/domains');
      if (domain) {
        const origin = websiteOrigin(domains.find(item => item.domain === domain)?.latest?.startUrl);
        siteMenu(domain, t('Audit history'), origin);
      }
      if (domain && !domains.some((item) => item.domain === domain)) domains.push({ domain });
      domains.sort((a, b) => a.domain.localeCompare(b.domain));
      picker.replaceChildren(new Option(t('All domains'), ''), ...domains.map((item) => new Option(item.domain, item.domain)));
      picker.value = domain;
      domainRetry.replaceChildren();
      picker.disabled = domains.length === 0;
    } catch (error) {
      domainRetry.replaceChildren(errorPanel('Could not load domains.', error, loadDomains));
    }
  }

  async function loadReports() {
    archive.setAttribute('aria-busy', 'true');
    archive.replaceChildren(loading('Loading saved audits…'));
    const offset = (page - 1) * PAGE_SIZE;
    try {
      const reports = await api(pathFor('/api/audits', { domain, limit: PAGE_SIZE + 1, offset: String(offset) }));
      const shown = reports.slice(0, PAGE_SIZE);
      range.textContent = shown.length ? t('Showing {range}', { range: isolateLtr((offset + 1) + '–' + (offset + shown.length)) }) : '';
      if (!shown.length) {
        const title = page > 1 ? 'No audits on this page' : domain ? 'No saved audits for this domain' : 'No saved audits yet';
        archive.replaceChildren(emptyState(title, page > 1 ? 'Audit counts may change as reports are added or removed.' : 'Save an audit to return to its findings later.',
          localLink(page > 1 ? pathFor('/history', { domain }) : '/run', page > 1 ? 'Back to first page' : 'Start an audit', 'button primary')));
        return;
      }
      const pageLink = (n, name) => localLink(pathFor('/history', { domain, page: n > 1 ? n : '' }), name, 'button lib-small-button');
      const previous = page > 1 ? pageLink(page - 1, 'Previous page') : null;
      const next = reports.length > PAGE_SIZE ? pageLink(page + 1, 'Next page') : null;
      const pager = previous || next ? el('nav', { class: 'lib-pagination', 'aria-label': 'Audit pages' },
        el('span', { class: 'muted' }, `Page ${page}`), el('div', { class: 'row' }, previous, next)) : null;
      archive.replaceChildren(gridTable(t('Saved audits'), [[t('Audit URL'), 'lib-primary-cell'], [t('Date and time')], [t('Score')],
        [t('Pages')], [t('Scored checks')], [t('Source')]], reportRows(shown), 'lib-archive-table'),
      el('p', { class: 'muted lib-archive-note' }, t('Counts cover scored checks across pages. Open a report to see diagnostic checks as well.')),
      ...(pager ? [pager] : []));
    } catch (error) {
      archive.replaceChildren(errorPanel('Could not load saved audits.', error, loadReports));
    } finally {
      archive.setAttribute('aria-busy', 'false');
    }
  }

  await Promise.all([loadDomains(), loadReports(), ...(domain ? [loadTrend(domain, trend)] : [])]);
}

function scheduleOutcome(run) {
  const outcome = run.status === 'missed' && run.missedCount ? counted(run.missedCount, 'missed run') : OUTCOMES[run.status] || run.status;
  const tone = ({ completed: 'positive', running: 'positive', failed: 'negative', missed: 'warning', interrupted: 'warning' })[run.status];
  return [date(run.dueAt), pill(outcome, tone),
    el('div', { class: 'lib-run-evidence' },
      run.alert && el('details', {},
        el('summary', {}, 'Regression alert · ', counted(run.alert.affectedPages, 'affected URL')),
        localLink(reportHref(run.baselineId), 'Baseline report'),
        el('p', {}, 'Up to 20 verified changes, failures first.'),
        ...run.alert.examples.map(item => el('p', {}, item.rule, ' · ', item.before, ' → ', item.after, ' · ',
          localLink(reportHref(run.auditId) + '#crawl-url=' + encodeURIComponent(item.url), item.url)))),
      run.monitorResult || '',
      !run.monitorResult && run.status === 'completed' && (!run.baselineId || !run.auditId) && el('span', {}, 'Comparable evidence unavailable'),
      run.error ? el('p', { class: 'muted' }, run.error) : null,
      run.baselineId && Number.isFinite(run.scoreDelta) ? el('span', {}, `${magnitude(run.scoreDelta)} points`) : null,
      Number.isFinite(run.regressedRules) ? el('span', {}, counted(run.regressedRules, 'regressed rule')) : null),
    run.auditId ? localLink(reportHref(run.auditId), t('Open report'), 'lib-strong-link') : '—'];
}

const linkedProfile = ({ options }) => options?.crawl === true && !options.urlList;
const unavailableDefault = (profiles) => profiles.some((profile) => profile.isDefault && !linkedProfile(profile));
const scheduleProfileHint = 'With no site default, the schedule uses saved audit settings. If a followed default changes to a non-linked scope, the scheduled run is recorded as failed.';

function scheduleProfileValues(profiles = []) {
  return [['default', 'Follow site default'], ['frozen', 'Keep saved audit settings'],
    ...profiles.filter(linkedProfile)
      .map((profile) => [String(profile.id), profileLabel(profile)])];
}

function binding(value) {
  return value === 'default' || value === 'frozen'
    ? { profileMode: value } : { profileMode: 'named', profileId: Number(value) };
}

function applyScheduleProfiles(select, profiles, selected = select.value) {
  const values = scheduleProfileValues(profiles);
  if (selected && !values.some(([value]) => value === selected)) values.push([selected, 'Unavailable saved profile']);
  select.replaceChildren(...values.map(([value, name]) => new Option(name, value)));
  select.querySelector('option[value="default"]').disabled = unavailableDefault(profiles);
  select.value = selected || 'default';
}

function monitorTiming(initial = 30, enabled = true) {
  const minutes = el('input', { type: 'number', min: 15, max: 720, value: initial, required: true });
  const preview = el('p', { class: 'muted', role: 'status' });
  const panel = el('div', { class: 'stack' }, labeled(t('Interval in minutes (15–720)'), minutes), preview);
  minutes.oninput = () => {
    const n = minutes.valueAsNumber;
    preview.textContent = minutes.validity.valid ? [
      t('Check noindex and title on the public start URL only. Up to {count} requests per day including robots.txt.', { count: 2 * Math.ceil(1440 / n) }),
      enabled ? t('Next check around {time}', { time: formatDate(new Date(Date.now() + n * 60000).toISOString()) })
        : t('First check {count} minutes after resuming', { count: n }),
      t('Keep Sonjoo running. No profile, sign-in or external delivery.'),
    ].join(' ') : '';
  };
  minutes.oninput();
  return { minutes, panel };
}

function scheduleForm(available, initialDomain, scheduledOrigins, created) {
  const domain = options(t('Domain to schedule'), [['', t('Choose a domain')], ...available.map((item) => [item.domain, item.domain])], initialDomain);
  const report = options(t('Saved audit'), [['', t('Choose a report')]], '');
  const interval = options(t('Frequency'), [['24', t('Daily')], ['168', t('Weekly')], ['monitor', t('Page monitor')]], '24');
  const profile = options(t('Schedule crawl profile'), scheduleProfileValues(), 'default');
  const profileStatus = el('p', { class: 'lib-form-notice muted', role: 'status' });
  const notice = el('p', { role: 'status', class: 'lib-form-notice muted' });
  const error = el('p', { role: 'alert', class: 'lib-form-notice lib-error-copy', hidden: true });
  const more = el('button', { type: 'button', class: 'button lib-small-button', hidden: true }, t('Load older reports'));
  const submit = el('button', { type: 'submit', class: 'button primary', disabled: true }, t('Create schedule'));
  const { minutes, panel } = monitorTiming();
  const monitorUrl = el('bdi', { dir: 'ltr' });
  panel.prepend(monitorUrl);
  const form = el('form', { class: 'lib-new-schedule-form' },
    el('div', { class: 'lib-schedule-form-fields' }, labeled(t('Domain to schedule'), domain), labeled(t('Saved audit'), report), labeled(t('Frequency'), interval)),
    el('div', { class: 'schedule-profile-field' }, labeled(t('Crawl profile for scheduled runs'), profile), profileStatus),
    panel, notice, error, el('div', { class: 'row lib-form-actions' }, submit, more));
  interval.onchange = () => {
    panel.hidden = minutes.disabled = interval.value !== 'monitor';
    profile.closest('.schedule-profile-field').hidden = !panel.hidden;
    minutes.oninput();
  };
  interval.onchange();
  let serial = 0;
  let offset = 0;
  let loading = false;
  let saving = false;
  let profileLoad = 0;
  let loadingProfiles = false;
  const known = new Map();
  function update() {
    monitorUrl.textContent = known.get(report.value) || '';
    submit.disabled = saving || loading || loadingProfiles || !report.value;
  }
  async function loadProfiles() {
    const request = ++profileLoad;
    const selected = known.get(report.value);
    applyScheduleProfiles(profile, [], 'default');
    profile.disabled = loadingProfiles = Boolean(selected);
    profileStatus.textContent = selected ? 'Loading linked crawl profiles…' : '';
    update();
    if (!selected) return;
    try {
      const profiles = await loadCrawlProfiles(selected);
      if (request !== profileLoad) return;
      applyScheduleProfiles(profile, profiles, unavailableDefault(profiles) ? 'frozen' : 'default');
      profileStatus.textContent = unavailableDefault(profiles)
        ? 'The current site default has a non-linked scope. Use saved audit settings or choose a linked crawl profile.'
        : scheduleProfileHint;
    } catch (failure) {
      if (request !== profileLoad) return;
      profileStatus.textContent = `Named profiles could not be loaded. ${failure.message}`;
      profile.value = 'frozen';
      profileStatus.append(' ', el('button', { type: 'button', class: 'button lib-small-button', onclick: loadProfiles }, 'Retry profiles'));
    } finally {
      if (request === profileLoad) {
        profile.disabled = loadingProfiles = false;
        update();
      }
    }
  }
  async function loadReports(append = false) {
    const request = ++serial;
    loading = Boolean(domain.value);
    error.hidden = true;
    if (!append) {
      report.replaceChildren(new Option(t('Choose a report'), ''));
      report.disabled = true;
      more.hidden = true;
      offset = 0;
      known.clear();
      loadProfiles();
    }
    update();
    if (!domain.value) {
      notice.textContent = '';
      return;
    }
    notice.textContent = 'Loading saved audits…';
    more.setAttribute('aria-disabled', 'true');
    try {
      const rows = await api(pathFor('/api/audits', { domain: domain.value, status: 'completed', includeValidation: 'false',
        limit: PAGE_SIZE, offset: String(offset) }));
      if (serial !== request) return;
      for (const row of rows) {
        if (known.has(row.auditId) || scheduledOrigins.has(websiteOrigin(row.startUrl))) continue;
        report.add(new Option(`${formatDate(row.startedAt)} · #${row.auditId.split('-').at(-1)} · ${row.startUrl}`, row.auditId));
        known.set(row.auditId, row.startUrl);
      }
      offset += rows.length;
      report.disabled = !known.size;
      more.hidden = rows.length < PAGE_SIZE;
      more.textContent = t('Load older reports');
      notice.textContent = known.size ? '' : 'No completed reports from an unscheduled website origin are shown.';
    } catch (failure) {
      if (serial !== request) return;
      notice.textContent = '';
      error.textContent = `Could not load reports. ${failure.message}`;
      error.hidden = false;
      more.hidden = false;
      more.textContent = 'Retry loading reports';
    } finally {
      if (serial === request) {
        loading = false;
        more.removeAttribute('aria-disabled');
        update();
      }
    }
  }
  domain.onchange = () => loadReports();
  report.onchange = () => { error.hidden = true; loadProfiles(); update(); };
  more.onclick = () => { if (!loading) loadReports(true); };
  form.onsubmit = async (event) => {
    event.preventDefault();
    if (saving || loading || loadingProfiles || !report.value) return;
    const selected = domain.value;
    const cadence = interval.value === 'monitor'
      ? { intervalHours: 24, monitorMinutes: minutes.valueAsNumber, profileMode: 'frozen' }
      : { intervalHours: Number(interval.value), ...binding(profile.value) };
    saving = minutes.disabled = true;
    error.hidden = true;
    submit.textContent = 'Creating schedule…';
    update();
    for (const control of [domain, report, interval, profile]) control.disabled = true;
    try {
      const detail = await api(`/api/audits/${encodeURIComponent(report.value)}`);
      if (detail.result?.extras?.crawlIndex?.scope?.mode === 'list') {
        throw new Error('Choose a saved website audit. URL-list audits can’t start a recurring website crawl.');
      }
      await api('/api/schedules', { method: 'POST', headers: json,
        body: JSON.stringify({ auditId: report.value, ...cadence }) });
      await created(selected);
    } catch (failure) {
      error.textContent = failure.message;
      error.hidden = false;
      if (document.activeElement === document.body) report.focus();
    } finally {
      saving = false;
      interval.onchange();
      submit.textContent = t('Create schedule');
      for (const control of [domain, report, interval, profile]) control.disabled = false;
      update();
    }
  };
  loadReports();
  return form;
}

function renderScheduleManager(host, { domain, state }) {
  const summary = el('p', { class: 'muted lib-monitor-summary', role: 'status' });
  const status = el('p', { class: 'lib-form-notice muted', role: 'status' });
  const issue = el('div');
  const list = el('div', { class: 'lib-schedule-list', 'aria-busy': 'true' }, loading('Loading scheduled crawls…'));
  const createBody = el('div');
  const create = el('details', { class: 'lib-new-schedule', id: 'new-schedule' }, el('summary', {}, icon('plus', 16), t('Create a schedule')), createBody);
  host.append(create, summary, status, issue, list);
  let snapshot = '';
  let rows = [];
  let pending = false;
  let serial = 0;
  let runState;
  let activeScheduleRun;
  const changing = new Set();

  function scheduleCard(schedule) {
    const { id, domain, enabled, intervalHours, nextAt, runs = [] } = schedule;
    const score = el('input', { type: 'number', min: 0, max: 100, required: true, value: schedule.alerts?.scoreDrop ?? 0 });
    const pages = el('input', { type: 'number', min: 0, max: 4294967295, required: true, value: schedule.alerts?.affectedPages ?? 0 });
    const alerts = el('details', { class: 'lib-run-history', 'data-schedule': 'alerts-' + id },
      el('summary', { 'data-schedule-control': id + '-alerts' }, 'Local regression alerts · ', schedule.alerts ? t('On') : t('Off')),
      el('form', { class: 'schedule-profile-editor', onsubmit: event => {
        event.preventDefault();
        mutate(schedule, { alerts: { scoreDrop: score.valueAsNumber, affectedPages: pages.valueAsNumber } }, 'alerts');
      } }, el('p', { class: 'muted' }, 'Alert when either minimum is reached. Zero disables that threshold. Results stay on this device.'),
        el('div', { class: 'row' }, labeled('Score drop', score), labeled('Affected URLs', pages),
          el('button', { type: 'submit', class: 'button lib-small-button' }, 'Save alert thresholds'))));
    const monitor = schedule.monitorMinutes;
    const frequency = monitor ? monitor + ' min' : intervalHours === 24 ? 'daily' : 'weekly';
    const timing = monitorTiming(monitor || 30, enabled);
    const observation = runs.find(run => run.monitorResult)?.monitorResult;
    const monitorForm = el('details', { class: 'lib-run-history', 'data-schedule': 'monitor-' + id },
      el('summary', {}, monitor ? 'Change interval' : 'Monitor one page instead'),
      el('form', { class: 'stack', onsubmit: event => {
        event.preventDefault();
        mutate(schedule, { monitorMinutes: timing.minutes.valueAsNumber }, 'frequency');
      } }, el('bdi', {}, schedule.sourceUrl), timing.panel,
      el('button', { type: 'submit', class: 'button lib-small-button' }, monitor ? 'Save interval' : 'Switch to page monitor')));
    monitorForm.ontoggle = timing.minutes.oninput;
    const following = frequency === 'daily' ? 'weekly' : 'daily';
    const mutation = (label, key, change) => el('button', { class: 'button lib-small-button', type: 'button',
      'aria-label': `${label} for ${domain}`, 'data-schedule-control': `${id}-${key}`, 'aria-disabled': changing.has(id) ? 'true' : null,
      onClick: () => mutate(schedule, change, key) }, label);
    const open = el('details', { class: 'lib-run-history', 'data-schedule': id },
      el('summary', {}, `Recent runs (${runs.length})`),
      runs.length ? gridTable(`Recent runs for ${domain}`, [['Due'], ['Outcome'], ['Change from baseline'], [t('Saved report')]], runs.map(scheduleOutcome)) :
        el('p', { class: 'lib-state muted' }, 'This crawl has no run history yet.'));
    const tracked = runState?.status === 'running' && runState.source === 'schedule' && runState.url === schedule.url;
    const savedMode = schedule.profileMode ?? 'frozen';
    const profileText = savedMode === 'frozen' ? 'Saved audit settings' : savedMode === 'named'
      ? schedule.profileAvailable === false ? 'Saved profile unavailable' : schedule.profileName || 'Saved crawl profile'
      : schedule.profileAvailable === false ? 'Site default unavailable'
        : schedule.profileName ? `Site default · ${schedule.profileName}` : 'Site default · saved audit fallback';
    const currentBinding = savedMode === 'named' ? String(schedule.profileId) : savedMode;
    const editorLabel = el('summary', { 'data-schedule-control': `${id}-profile` }, 'Change crawl profile');
    const editor = el('details', { class: 'lib-run-history schedule-profile-controls', 'data-schedule': `profile-${id}` }, editorLabel);
    const select = options(t('Schedule crawl profile'), scheduleProfileValues(), 'default');
    applyScheduleProfiles(select, [], currentBinding);
    const saveProfile = el('button', { type: 'submit', class: 'button lib-small-button', disabled: true }, 'Save schedule profile');
    const profileMessage = el('p', { class: 'muted lib-meta', role: 'status' });
    const profileForm = el('form', { class: 'schedule-profile-editor' },
      el('div', { class: 'row' }, labeled(t('Crawl profile'), select), saveProfile), profileMessage);
    editor.append(profileForm);
    let profileLoaded = false;
    let profileLoading = false;
    async function fillProfiles() {
      if (profileLoaded || profileLoading || !editor.open) return;
      profileLoading = true;
      select.disabled = true;
      profileMessage.textContent = 'Loading linked crawl profiles…';
      try {
        const profiles = await loadCrawlProfiles(schedule.sourceUrl || schedule.url);
        applyScheduleProfiles(select, profiles, currentBinding);
        profileLoaded = true;
        profileMessage.textContent = unavailableDefault(profiles)
          ? 'The current site default has a non-linked scope. Use saved audit settings or choose a linked crawl profile.'
          : scheduleProfileHint;
      } catch (error) {
        profileMessage.textContent = error.message;
        profileMessage.append(' ', el('button', { type: 'button', class: 'button lib-small-button', onclick: fillProfiles }, 'Retry profiles'));
      } finally {
        profileLoading = false;
        select.disabled = false;
      }
    }
    editor.ontoggle = fillProfiles;
    select.onchange = () => { saveProfile.disabled = currentBinding === select.value; };
    profileForm.onsubmit = (event) => {
      event.preventDefault();
      if (!saveProfile.disabled && !profileLoading) {
        saveProfile.disabled = true;
        mutate(schedule, binding(select.value), 'profile');
      }
    };
    return el('article', { class: 'lib-schedule-row', 'aria-label': `Schedule for ${domain}` },
      el('div', { class: 'lib-schedule-top' }, el('div', { class: 'lib-identity' },
        el('span', { class: 'lib-site-icon', 'aria-hidden': 'true' }, icon('clock', 17)), el('div', {},
          el('h3', {}, localLink(pathFor('/sites', { domain }), domain, 'lib-strong-link')),
          el('p', { class: 'lib-meta' }, schedule.url),
          el('p', { class: 'lib-meta' }, monitor ? ['Last successful check · ', date(schedule.lastCheck),
            ' · ', observation || (schedule.lastCheck ? 'Outside recent runs' : 'Awaiting first check'),
            runs[0] && !runs[0].monitorResult && ' · Check recent runs for gaps'] : profileText))),
      el('div', { class: 'lib-schedule-facts' }, tracked ? localLink(pathFor('/activity', { run: runState.runId }), pill(t('Running'), 'positive')) : scheduleState(schedule),
        el('span', { class: 'lib-meta' }, enabled && nextAt ? 'Next run ' : 'Cadence ', enabled && nextAt ? date(nextAt) : frequency))),
      monitor && /(?:New|Recovered) ·/.test(observation) && el('strong', {}, 'Page changed. Review recent runs.'),
      !monitor && runs[0]?.alert && el('strong', {}, 'Regression alert in the latest run. Review recent runs.'),
      !monitor && editor, !monitor && alerts, monitorForm, open,
      el('div', { class: 'lib-schedule-actions' }, mutation(monitor ? 'Switch to daily crawl' : `Switch to ${following}`, 'frequency', { intervalHours: following === 'daily' ? 24 : 168 }),
        mutation(enabled ? t('Pause schedule') : t('Resume schedule'), 'enabled', { enabled: !enabled })));
  }

  function show(focusKey) {
    const opened = new Set([...list.querySelectorAll('details[open]')].map((detail) => detail.dataset.schedule));
    const scoped = domain ? rows.filter((item) => item.domain === domain) : rows;
    const visible = scoped.filter((item) => state === 'active' ? item.enabled : state === 'paused' ? !item.enabled : true);
    const active = scoped.filter(item => item.enabled).length;
    summary.textContent = t('{active} active · {paused} paused', { active, paused: scoped.length - active });
    if (!visible.length) {
      const action = scoped.length ? localLink(pathFor('/schedules', { domain }), t('Show all schedules'), 'button') : null;
      list.replaceChildren(emptyState(scoped.length ? t(state === 'paused' ? 'No paused schedules' : 'No active schedules') : t('No scheduled crawls'),
        scoped.length ? t('Choose another monitoring status to see more schedules.') : t('Set up a recurring crawl from a saved website audit.'), action));
    } else list.replaceChildren(...visible.map(scheduleCard));
    for (const detail of list.querySelectorAll('details')) detail.open = opened.has(detail.dataset.schedule);
    if (focusKey) {
      const control = [...list.querySelectorAll('[data-schedule-control]')].find((item) => item.dataset.scheduleControl === focusKey);
      (control || host.closest('section')?.querySelector('h2'))?.focus({ preventScroll: true });
    }
  }

  async function load({ quiet = false, focusKey } = {}) {
    if (pending && quiet) return false;
    const request = ++serial;
    pending = true;
    if (!quiet) list.setAttribute('aria-busy', 'true');
    try {
      const schedules = await api('/api/schedules');
      if (request !== serial) return true;
      const value = JSON.stringify(schedules);
      if (value !== snapshot || focusKey) {
        rows = schedules;
        snapshot = value;
        const focused = document.activeElement;
        show(focused === document.body ? focusKey : focused?.dataset?.scheduleControl);
      }
      issue.replaceChildren();
      return true;
    } catch (error) {
      if (request !== serial) return true;
      if (!quiet || !snapshot) issue.replaceChildren(errorPanel(t('Could not load schedules.'), error, () => load()));
      if (!snapshot) list.replaceChildren();
      return false;
    } finally {
      if (request === serial) {
        pending = false;
        list.setAttribute('aria-busy', 'false');
      }
    }
  }

  async function mutate(schedule, change, control) {
    if (changing.has(schedule.id)) return;
    const focusKey = `${schedule.id}-${control}`;
    changing.add(schedule.id);
    for (const related of list.querySelectorAll('[data-schedule-control]')) {
      if (related.dataset.scheduleControl.startsWith(`${schedule.id}-`)) related.setAttribute('aria-disabled', 'true');
    }
    issue.replaceChildren();
    status.textContent = `Updating the schedule for ${schedule.domain}…`;
    try {
      await api(`/api/schedules/${encodeURIComponent(schedule.id)}`, { method: 'PATCH', headers: json, body: JSON.stringify(change) });
      changing.delete(schedule.id);
      if (await load({ focusKey })) status.textContent = `Schedule for ${schedule.domain} updated.`;
      else status.textContent = 'The schedule was updated. Refresh to see the latest settings.';
    } catch (error) {
      status.textContent = '';
      issue.replaceChildren(errorPanel('Could not update the schedule.', error, () => mutate(schedule, change, control)));
    } finally {
      changing.delete(schedule.id);
      for (const related of list.querySelectorAll('[data-schedule-control]')) {
        if (related.dataset.scheduleControl.startsWith(`${schedule.id}-`)) related.removeAttribute('aria-disabled');
      }
    }
  }

  async function prepareForm() {
    if (!create.open || createBody.querySelector('form')) return;
    createBody.replaceChildren(loading('Loading saved domains…'));
    try {
      const [domains, schedules] = await Promise.all([api('/api/domains'), api('/api/schedules')]);
      if (!domains.length) {
        createBody.replaceChildren(el('div', { class: 'lib-new-schedule-form' },
          el('div', { class: 'row' }, el('span', {}, 'Save a website audit before scheduling a crawl.'),
            localLink('/run?crawl=true', 'Set up a website audit'))));
        return;
      }
      const scheduledOrigins = new Set(schedules.map((schedule) => schedule.origin || websiteOrigin(schedule.url)));
      createBody.replaceChildren(scheduleForm(domains, domain, scheduledOrigins, async (selected) => {
        create.open = false;
        createBody.replaceChildren();
        await load();
        status.textContent = `Schedule created for ${selected}.`;
        create.querySelector('summary').focus({ preventScroll: true });
      }));
    } catch (error) {
      createBody.replaceChildren(errorPanel('Could not load available domains.', error, prepareForm));
    }
  }
  create.addEventListener('toggle', () => {
    if (!create.open && location.hash === '#new-schedule') history.replaceState(null, '', location.pathname + location.search);
    prepareForm();
  });
  if (location.hash === '#new-schedule') create.open = true;
  subscribeRun((state) => {
    const now = state?.source === 'schedule' && state.status === 'running' ? state : null;
    const current = now?.runId;
    if (activeScheduleRun !== current) {
      runState = now;
      activeScheduleRun = current;
      if (snapshot) show(document.activeElement?.dataset?.scheduleControl);
      load({ quiet: true });
    }
  });
  window.setInterval(() => { if (!document.hidden && !changing.size) load({ quiet: true }); }, 15000);
  return load();
}

export async function renderSchedules(main, { url }) {
  main.classList.add('studio-library');
  const domain = url.searchParams.get('domain') || '';
  const status = options(t('Schedule status'), [['', t('All schedules')], ['active', t('Active')], ['paused', t('Paused')]], url.searchParams.get('state'));
  const picker = options(t('Monitoring domain'), [['', t('All domains')], ...(domain ? [[domain, domain]] : [])], domain);
  const pickerError = el('div');
  const manager = el('div');
  main.append(pageHeader({ title: t('Schedules'), actions: localLink('/activity', t('Activity'), 'button') }),
    el('section', { class: 'panel lib-panel', 'aria-labelledby': 'monitoring-title' },
      el('div', { class: 'lib-panel-head' }, el('h2', { id: 'monitoring-title', tabindex: '-1' }, t('Scheduled crawls')),
        localLink(pathFor('/history', { domain }), t('Browse reports'))),
      el('p', { class: 'lib-monitor-description muted' }, t('Sonjoo must be running when a crawl is due. A run delayed by five minutes or more is recorded as missed.')),
      el('div', { class: 'lib-toolbar' }, labeled(t('Monitoring domain'), picker), labeled(t('Schedule status'), status)), pickerError, manager));
  const change = () => location.assign(pathFor('/schedules', { domain: picker.value, state: status.value }));
  picker.onchange = change;
  status.onchange = change;
  async function loadDomains() {
    picker.disabled = true;
    try {
      const [domains, schedules] = await Promise.allSettled([api('/api/domains'), api('/api/schedules')]);
      const choices = new Set([...(domains.status === 'fulfilled' ? domains.value : []), ...(schedules.status === 'fulfilled' ? schedules.value : [])].map((item) => item.domain));
      if (domain) {
        choices.add(domain);
        const origin = websiteOrigin(domains.value?.find(item => item.domain === domain)?.latest?.startUrl);
        siteMenu(domain, t('Schedules'), origin);
      }
      picker.replaceChildren(new Option(t('All domains'), ''), ...[...choices].sort().map((value) => new Option(value, value)));
      picker.value = domain;
      picker.disabled = !choices.size;
      if (domains.status === 'rejected' && schedules.status === 'rejected') throw domains.reason;
      pickerError.replaceChildren();
    } catch (error) {
      pickerError.replaceChildren(errorPanel('Could not load domains.', error, loadDomains));
    }
  }
  await Promise.all([loadDomains(), renderScheduleManager(manager, { domain, state: status.value })]);
}
