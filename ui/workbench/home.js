import { api, auditStamp, emptyState, sharedDestination, siteMark, domainTrendPath, el, formatDate, historyScoreNote, icon, chartPoints, pageHeader, repairName, reportHref, scoreChart, scoringModelLabel, table } from './core.js';
import { subscribeRun } from './live.js';

const addAudit = () => el('a', { class: 'button primary', href: '/run' }, icon('plus', 17), 'New audit');
const detailLink = (href, label) => el('a', { class: 'inline-action', href }, label, icon('arrow', 16));
const reportTitle = (audit) => audit.startUrl || audit.domain || 'Saved audit';

function renderTable(rows) {
  return table(['Website', 'Date', 'Pages', 'Score'], rows.map((audit) => {
    const time = auditStamp(audit.auditId, audit.startedAt);
    const validation = audit.source === 'validation';
    const note = !validation && historyScoreNote(audit);
    return [
      el('div', {},
        el('a', { href: reportHref(audit.auditId) + (validation ? '#fix-validation' : '') }, siteMark(reportTitle(audit)), el('bdi', {}, reportTitle(audit))),
        el('small', { class: 'overview-pages muted' }, audit.pagesAudited + (audit.pagesAudited === 1 ? ' page' : ' pages')),
        (validation || audit.source === 'schedule') && el('span', { class: 'overview-origin muted' }, validation ? 'Fix validation' : 'Scheduled crawl')),
      time,
      audit.pagesAudited,
      el('div', {}, el('strong', { class: 'overview-result' + (note ? ' uncertain' : ''), title: note || null },
        validation ? 'Scoped' : note ? historyScoreNote(audit, true) : audit.overallScore == null ? 'No score' : `${audit.overallScore} / 100`),
        !validation && el('small', { class: 'overview-origin muted' }, scoringModelLabel(audit.scoringVersion))),
    ];
  }), { label: 'Recent audit reports' });
}

export async function priorities(host, audit) {
  const href = reportHref(audit.auditId);
  const items = el('div', { role: 'status' }, 'Looking for fixes…');
  host.replaceChildren(items);
  try {
    const fixes = await api('/api' + href + '?view=priorities');
    if (!host.isConnected) return;
    if (fixes.length) {
      const [first] = fixes;
      const action = fix => href + '#fix-' + encodeURIComponent(fix.ruleId);
      const main = el('div', { class: 'stack' }, el('h2', {}, repairName(first)),
        first.recommendation && el('p', { class: 'muted' }, first.recommendation),
        el('div', { class: 'row' }, el('a', { href: action(first), class: 'button primary' }, 'Review fix', icon('arrow', 17)),
          detailLink(href + '#fix-queue', 'All issues')));
      host.replaceChildren(main, sharedDestination(first) ?? (fixes.length > 1
        ? el('div', { class: 'more-fixes' }, el('h3', {}, 'Next priorities'),
          fixes.slice(1).map(fix => detailLink(action(fix), repairName(fix))))
        : el('p', { class: 'muted' }, first.affectedUrls ? first.affectedUrls + ' affected URLs' : 'Review the recorded evidence.')));
    } else {
      host.replaceChildren(el('h2', {}, 'No prioritized fixes'),
        detailLink(href + '#report-findings', 'Review all checks'));
    }
  } catch {
    items.replaceChildren('Could not load suggestions. ', detailLink(href + '#fix-queue', 'Open Issues'));
  }
}

export function latestOutcomes(row) {
  const values = [['Failed', 'fail', row.failedCount], ['Warnings', 'warn', row.warningCount], ['Passed', 'pass', row.passedCount]];
  if (!values.every(([, , n]) => Number.isInteger(n) && n >= 0)) return null;
  const total = values.reduce((sum, [, , n]) => sum + n, 0);
  if (!total) return null;
  const meter = el('div', { class: 'outcome-track', 'aria-hidden': 'true' });
  const legend = el('dl', { class: 'outcome-legend' });
  for (const [label, tone, n] of values) {
    const part = el('span', { class: tone });
    part.style.flexGrow = String(n);
    meter.append(part);
    legend.append(el('div', { class: tone }, el('dt', {}, label), el('dd', {}, n.toLocaleString())));
  }
  return el('div', { class: 'audit-outcomes' },
    el('div', { class: 'overview-subhead' }, el('h3', {}, 'Scored checks across pages'),
      detailLink(reportHref(row.auditId) + '#report-findings', 'All checks')), meter, legend);
}

function siteSnapshot(domains) {
  const items = domains.filter(item => item.latest).slice(0, 6);
  return el('section', { class: 'overview-sites', 'aria-labelledby': 'portfolio-title' },
    el('header', {}, el('h2', { id: 'portfolio-title' }, 'Latest results by site'), detailLink('/sites', 'All sites')),
    table(['Site', 'Pages', 'Latest score', 'Change', 'History'], items.map(({ domain, latest, scoreDelta, auditCount, scoringModelChanged }) => {
      const report = reportHref(latest.auditId);
      const note = historyScoreNote(latest, true);
      const change = Number.isFinite(scoreDelta) && !scoringModelChanged;
      return [
        el('a', { class: 'site-anchor', href: '/sites?' + new URLSearchParams({ domain }) }, siteMark(domain), el('bdi', {}, domain)),
        [latest.pagesAudited, el('span', { class: 'overview-unit' }, latest.pagesAudited === 1 ? ' page' : ' pages')],
        el('a', { href: report, class: note ? 'uncertain' : '' }, note ?? (latest.overallScore == null ? 'No score' : latest.overallScore + ' / 100')),
        change ? el('a', { href: report + '#audit-comparison', title: 'Compare scopes and settings before interpreting score changes' },
          (scoreDelta > 0 ? '+' : '') + scoreDelta + ' pts') : el('span', { class: 'muted' }, scoringModelChanged ? 'Model changed' : '—'),
        el('a', { href: '/history?' + new URLSearchParams({ domain }) }, auditCount + (auditCount === 1 ? ' audit' : ' audits')),
      ];
    }), { label: 'Recent sites' }));
}

function scheduledCard(host, schedules) {
  const upcoming = schedules.filter((item) => item.enabled && item.nextAt)
    .sort((a, b) => a.nextAt.localeCompare(b.nextAt))[0];
  if (!upcoming) {
    host.replaceChildren(el('p', { class: 'muted' }, 'All schedules are paused.'));
    return;
  }
  host.replaceChildren(el('strong', {}, upcoming.domain),
    el('p', { class: 'muted' }, `${upcoming.intervalHours === 24 ? 'Daily' : 'Weekly'} · `,
      el('time', { datetime: upcoming.nextAt }, formatDate(upcoming.nextAt))));
}

function runCard(host, run) {
  if (!run?.runId) {
    host.replaceChildren();
    return;
  }
  const running = run.status === 'running';
  const href = running ? `/activity?${new URLSearchParams({ run: run.runId })}`
    : run.auditId ? reportHref(run.auditId) : `/activity?${new URLSearchParams({ run: run.runId })}`;
  const expired = run.status === 'complete' && !run.auditId && Date.now() - Date.parse(run.finishedAt) >= 15 * 60 * 1000;
  const label = run.source === 'validation' ? {
    running: 'Validating fixes', complete: 'Validation complete', cancelled: 'Validation cancelled', error: 'Validation inconclusive',
  }[run.status] : { running: run.source === 'schedule' ? 'Scheduled crawl running' : 'Audit running',
    complete: run.auditId ? 'Report saved' : expired ? 'Temporary report expired' : 'Temporary report ready',
    cancelled: 'Audit cancelled', error: 'Audit failed' }[run.status];
  const progress = run.activity || (run.pages?.completed ? `${run.pages.completed} pages checked` : 'Starting…');
  host.replaceChildren(...[el('span', { class: `pill ${run.status === 'error' ? 'danger' : running ? 'info' : 'ok'}` }, label ?? 'Audit activity'),
    el('strong', {}, run.url ?? 'Audit'),
    running && el('p', { class: 'muted' }, progress),
    run.status === 'error' && run.error?.message && el('p', { class: 'muted' }, run.error.message),
    !expired && detailLink(href, running ? 'View activity' : run.status === 'complete' && run.auditId ? 'Open report' : 'View outcome')].filter(Boolean));
}

export function renderHome(main) {
  const activeSites = el('dd', {}, '—');
  const savedReports = el('dd', {}, '—');
  const activeSchedules = el('dd', {}, '—');
  const health = el('section', { class: 'health-panel', 'aria-label': 'Latest audit' });
  const sites = el('div', { class: 'overview-site-list', hidden: true });
  const filterDomain = () => new URLSearchParams(location.hash.slice(1)).get('site') || '';
  let domains = [];
  const siteError = el('div');
  const next = el('div', { class: 'overview-operational' });
  const activity = el('div', { class: 'overview-operational', role: 'status' });
  const reports = el('div', { class: 'overview-report-body' });
  const site = el('select', { 'aria-label': 'Filter audits by site', hidden: true, onchange: changeScope });
  function selectDomain(domain) {
    if (domain && ![...site.options].some(option => option.value === domain)) site.add(new Option(domain, domain));
    site.value = domain;
    site.hidden = !domain && domains.length < 2;
    const link = document.getElementById('project-link');
    link.textContent = domain || 'All sites';
    link.href = domain ? '/sites?' + new URLSearchParams({ domain }) : '/sites';
  }
  function changeScope() {
    selectDomain(site.value);
    history.replaceState(null, '', site.value ? '/#' + new URLSearchParams({ site: site.value }) : '/');
    latest = null;
    sites.hidden = !!site.value || domains.length < 2;
    counts.hidden = board.hidden = true;
    trend.replaceChildren();
    loadReports();
  }
  const allReports = detailLink('/history', 'All reports');
  const suggestions = el('aside', { class: 'overview-suggestions' });
  const counts = el('dl', { class: 'overview-counts', 'aria-label': 'All sites', hidden: true },
    el('div', {}, el('dt', {}, icon('sites', 19), el('a', { href: '/sites' }, 'Audited sites')), activeSites),
    el('div', {}, el('dt', {}, icon('reports', 19), el('a', { href: '/history' }, 'Audits excluding validations')), savedReports),
    el('div', {}, el('dt', {}, icon('schedule', 19), el('a', { href: '/schedules?state=active' }, 'Active schedules')), activeSchedules));
  const recent = el('section', { class: 'overview-reports', 'aria-labelledby': 'recent-audits-title', hidden: true },
    el('header', {}, el('h2', { id: 'recent-audits-title' }, 'Recent reports'), allReports), reports);
  const operations = el('aside', { class: 'overview-operations', 'aria-label': 'Operations' },
    el('section', { hidden: true }, el('h2', {}, 'Workspace activity'), activity),
    el('section', { hidden: true }, el('h2', {}, 'Next workspace crawl'), next, detailLink('/schedules', 'Manage schedules')));
  const heading = pageHeader({ title: 'Audit overview', actions: [site, el('div', { class: 'overview-mobile-action' }, addAudit())] });
  const board = el('div', { class: 'overview-board' });
  const setup = el('div', { hidden: true });
  const trend = el('div', { class: 'health-plot' });
  board.append(el('div', { class: 'overview-investigation' }, health, suggestions), trend);
  main.replaceChildren(heading, siteError, setup, counts, operations, board, sites, recent);

  let generation = 0;
  let domainGeneration = 0;
  let latest;
  let activityKey;
  let outcome;

  function showError(host, title, action) {
    const message = el('p', { role: 'alert' }, title);
    const retry = el('button', { type: 'button', onClick: action }, 'Retry');
    host.replaceChildren(el('div', { class: 'overview-feedback' }, message, retry));
  }

  async function loadDomains() {
    const request = ++domainGeneration;
    try {
      const data = await api('/api/domains');
      if (request !== domainGeneration) return;
      domains = data;
      siteError.replaceChildren();
      const selected = filterDomain();
      if (domains.length !== site.options.length - 1 || domains.some((item, i) => item.domain !== site.options[i + 1].value)) {
        site.replaceChildren(new Option('All sites', ''), ...domains.map(item => new Option(item.domain, item.domain)));
      }
      selectDomain(selected);
      sites.hidden = !!site.value || domains.length < 2;
      if (domains.length > 1) {
        const active = sites.contains(document.activeElement) ? document.activeElement.getAttribute('href') : null;
        sites.replaceChildren(siteSnapshot(domains));
        if (active) [...sites.querySelectorAll('a')].find(item => item.getAttribute('href') === active)?.focus({ preventScroll: true });
      }
      activeSites.textContent = domains.length;
      savedReports.textContent = domains.reduce((sum, item) => sum + item.auditCount, 0);
    } catch {
      if (request !== domainGeneration) return;
      sites.hidden = true;
      showError(siteError, 'Could not load the site list.', loadDomains);
      activeSites.textContent = '—';
      savedReports.textContent = '—';
    }
  }

  async function loadSchedules() {
    if (!next.hasChildNodes()) next.append(el('p', { class: 'muted', role: 'status' }, 'Loading schedules…'));
    try {
      const schedules = await api('/api/schedules');
      activeSchedules.textContent = schedules.filter((item) => item.enabled).length;
      next.parentElement.hidden = !schedules.length;
      scheduledCard(next, schedules);
    } catch {
      activeSchedules.textContent = '—';
      next.parentElement.hidden = false;
      showError(next, 'Could not load schedules.', loadSchedules);
    }
  }

  async function loadReports() {
    const request = ++generation;
    const domain = site.value;
    const filter = domain ? '&domain=' + encodeURIComponent(domain) : '';
    if (!latest) {
      health.replaceChildren();
      suggestions.replaceChildren();
      recent.hidden = true;
    }
    if (!health.hasChildNodes()) board.hidden = false;
    if (!health.hasChildNodes()) health.append(el('p', { class: 'overview-feedback', role: 'status' }, 'Loading latest audit…'));
    try {
      const rows = await api('/api/audits?limit=6' + filter);
      const audit = rows.find((row) => row.source !== 'validation')
        ?? (rows.length ? (await api('/api/audits?limit=1&includeValidation=false' + filter))[0] : null);
      if (request !== generation) return;
      const identity = JSON.stringify([rows, audit]);
      if (identity === latest) return;
      latest = identity;
      recent.hidden = !rows.length;
      counts.hidden = !rows.length || !!domain;
      allReports.href = '/history' + (domain ? '?domain=' + encodeURIComponent(domain) : '');
      const focus = reports.contains(document.activeElement) ? document.activeElement.getAttribute('href') : null;
      if (rows.length) reports.replaceChildren(renderTable(rows));
      else reports.replaceChildren();
      if (focus) [...reports.querySelectorAll('a')].find((item) => item.getAttribute('href') === focus)?.focus({ preventScroll: true });
      const welcome = !audit && !rows.length && !domain;
      board.hidden = !audit;
      heading.hidden = welcome;
      setup.hidden = !welcome;
      trend.replaceChildren();
      if (welcome && !setup.hasChildNodes()) {
        const { renderSetup } = await import('./run.js');
        if (!setup.hasChildNodes() && request === generation) renderSetup(setup, { url: new URL(location.href), welcome: true });
      }
      if (!audit) {
        if (domain && !rows.length) {
          health.replaceChildren(emptyState('No saved audits for ' + domain,
            'Choose another site or start an audit.', detailLink('/', 'All sites')));
          suggestions.replaceChildren();
          board.hidden = false;
        }
        return;
      }
      const fixes = el('div', { class: 'overview-priorities' });
      suggestions.replaceChildren(fixes);
      priorities(fixes, audit);
      const report = reportHref(audit.auditId);
      const compare = detailLink(reportHref(audit.auditId) + '#audit-comparison', 'Compare audits');
      compare.hidden = true;
      health.replaceChildren(el('div', { class: 'health-current' },
        el('div', { class: 'health-identity' }, siteMark(reportTitle(audit)),
          el('div', {}, el('span', { class: 'muted' }, 'Latest audit'),
            el('h2', {}, el('a', { href: '/sites?' + new URLSearchParams({ domain: audit.domain }) }, audit.domain || reportTitle(audit))))),
        el('a', { href: report, class: 'button' }, 'Open report', icon('arrow', 16))),
        el('div', { class: 'health-meta muted' },
          el('strong', { class: historyScoreNote(audit) ? 'uncertain' : '' }, historyScoreNote(audit, true)
            ?? (Number.isFinite(audit.overallScore) ? audit.overallScore + ' / 100' : 'No score')),
          el('time', { datetime: audit.startedAt }, formatDate(audit.startedAt)),
          Number.isFinite(audit.pagesAudited) && (audit.hasCrawlInventory
            ? el('a', { href: report + '#crawl-explorer' }, audit.pagesAudited + (audit.pagesAudited === 1 ? ' page checked' : ' pages checked'))
            : el('span', {}, audit.pagesAudited + (audit.pagesAudited === 1 ? ' page checked' : ' pages checked')))),
        latestOutcomes(audit));
      const history = detailLink('/history?' + new URLSearchParams({ domain: audit.domain }), 'Score history');
      try {
        const points = await api(domainTrendPath(audit.domain, 8));
        if (request !== generation) return;
        compare.hidden = points.length < 2;
        const eligible = chartPoints(points);
        if (eligible.length > 1) {
          trend.replaceChildren(el('div', { class: 'overview-subhead' },
            el('h3', {}, audit.domain + ' · ' + eligible.length + ' scored audits'), history, compare), scoreChart(eligible));
        } else {
          health.append(el('div', { class: 'row health-links' }, history, compare));
        }
      } catch {
        if (request === generation) health.append(el('p', { class: 'muted' }, 'Score history is unavailable.'));
      }
    } catch {
      if (request !== generation || latest) return;
      suggestions.replaceChildren();
      board.hidden = false;
      showError(health, 'Could not open the latest report.', loadReports);
    }
  }

  const refresh = () => { loadDomains(); loadReports(); loadSchedules(); };
  site.add(new Option('All sites', ''));
  selectDomain(filterDomain());
  refresh();
  window.addEventListener('hashchange', () => {
    if (filterDomain() !== site.value) {
      selectDomain(filterDomain());
      changeScope();
    }
  });
  subscribeRun((run) => {
    const key = JSON.stringify([run?.runId, run?.status, run?.auditId, run?.activity, run?.pages?.completed]);
    if (key !== activityKey) {
      activityKey = key;
      const retainFocus = activity.contains(document.activeElement);
      activity.parentElement.hidden = !run?.runId;
      const urgent = run?.status === 'running' || (run?.status === 'complete' && !run.auditId);
      operations.classList.toggle('has-live-run', urgent);
      runCard(activity, run);
      if (retainFocus) {
        const updatedLink = activity.querySelector('a');
        const heading = activity.previousElementSibling;
        heading.tabIndex = -1;
        (updatedLink ?? heading).focus({ preventScroll: true });
      }
    }
    const complete = run?.status === 'complete' && `${run.runId}:${run.auditId ?? ''}`;
    if (complete && complete !== outcome) {
      outcome = complete;
      refresh();
    }
  });
  window.addEventListener('focus', refresh);
  window.addEventListener('pageshow', (event) => { if (event.persisted) refresh(); });
}
