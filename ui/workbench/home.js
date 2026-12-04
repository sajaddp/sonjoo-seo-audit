import { api, domainTrendPath, el, emptyState, formatDate, icon, latestModelHistory, pageHeader, reportHref, scoreHeadlineWithheld, scoringModelLabel, table } from './core.js';
import { subscribeRun } from './live.js';

const addAudit = () => el('a', { class: 'button primary', href: '/run' }, icon('plus', 17), 'New audit');
const detailLink = (href, label) => el('a', { class: 'inline-action', href }, label, icon('arrow', 16));
const reportTitle = (audit) => audit.startUrl || audit.domain || 'Saved audit';

function renderTable(rows) {
  return table(['Website', 'Date', 'Pages', 'Score'], rows.map((audit) => {
    const time = el('time', { datetime: audit.startedAt }, formatDate(audit.startedAt));
    const validation = audit.source === 'validation';
    const withheld = scoreHeadlineWithheld(audit);
    return [
      el('div', {},
        el('a', { href: reportHref(audit.auditId) + (validation ? '#fix-validation' : '') }, reportTitle(audit)),
        el('small', { class: 'overview-compact-date muted' }, time.cloneNode(true)),
        (validation || audit.source === 'schedule') && el('span', { class: 'overview-origin muted' }, validation ? 'Fix validation' : 'Scheduled crawl')),
      time,
      audit.pagesAudited,
      el('div', {}, el('strong', { class: 'overview-result' }, validation ? 'Scoped'
        : withheld ? 'Insufficient evidence' : audit.overallScore == null ? 'No score' : `${audit.overallScore} / 100`),
      !validation && el('small', { class: 'overview-origin muted' }, scoringModelLabel(audit.scoringVersion, audit.scoringPolicyRevision)
        + (!withheld && audit.scoreState === 'incomplete' && Number.isFinite(audit.overallScore) ? ' · Provisional' : ''))),
    ];
  }), { label: 'Recent audit reports' });
}

function quickStart() {
  return el('div', { class: 'health-empty' },
    el('div', { class: 'empty-icon', 'aria-hidden': 'true' }, icon('sites', 26)),
    el('h2', {}, 'Audit your first site'),
    el('p', {}, 'Start with a URL you have permission to audit. Saved reports appear here after your first run.'),
    el('form', { class: 'health-first-form', method: 'get', action: '/run' },
      el('label', { class: 'field' }, el('span', { class: 'label' }, 'Website URL'),
        el('input', { name: 'url', type: 'text', placeholder: 'example.com', inputmode: 'url', autocomplete: 'url', required: true })),
      el('button', { type: 'submit' }, 'Set up audit', icon('arrow', 17))),
    detailLink('/run?mode=list', 'Use a URL list instead'));
}

function healthChart(points) {
  const width = 460;
  const height = 152;
  const left = 32;
  const right = width - 18;
  const top = 14;
  const bottom = height - 19;
  const range = right - left;
  const pointsXY = points.map(({ score }, i) => [
    points.length === 1 ? (left + right) / 2 : left + i / (points.length - 1) * range,
    bottom - (bottom - top) * Math.max(0, Math.min(score, 100)) / 100,
  ]);
  const make = (name, attributes, text) => {
    const node = document.createElementNS('http://www.w3.org/2000/svg', name);
    for (const [key, val] of Object.entries(attributes)) node.setAttribute(key, val);
    if (text) node.textContent = text;
    return node;
  };
  const svg = make('svg', { viewBox: `0 0 ${width} ${height}`, 'aria-hidden': 'true', focusable: 'false' });
  for (const label of [100, 50, 0]) {
    const y = bottom - label / 100 * (bottom - top);
    svg.append(make('line', { class: 'plot-rule', x1: left, x2: right, y1: y, y2: y }),
      make('text', { class: 'plot-label', x: 23, y: y + 4, 'text-anchor': 'end' }, String(label)));
  }
  for (const [x, y] of pointsXY) svg.append(make('circle', { class: 'plot-point', cx: x, cy: y, r: 4 }));
  const formatDay = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' });
  const day = (value) => Number.isFinite(Date.parse(value)) ? formatDay.format(new Date(value)) : '';
  const first = day(points[0].date);
  const last = day(points.at(-1).date);
  return el('figure', { class: 'health-chart' },
    el('figcaption', {}, points.length === 1 ? 'First recorded score' : `Recorded scores from ${points.length} audits`),
    svg,
    el('div', { class: 'chart-dates', 'aria-hidden': 'true' }, first, last !== first && el('span', {}, last)),
    points.length > 1 && el('p', { class: 'health-chart-note' }, 'Scope and settings can differ between audits.'),
    el('ol', { class: 'sr-only', 'aria-label': 'Audit scores oldest to newest' }, points.map((point) =>
      el('li', {}, `${formatDate(point.date)} · ${point.score} out of 100`))));
}

function scheduledCard(host, schedules) {
  const upcoming = schedules.filter((item) => item.enabled && item.nextAt)
    .sort((a, b) => a.nextAt.localeCompare(b.nextAt))[0];
  if (!upcoming) {
    host.replaceChildren(el('p', { class: 'muted' }, schedules.length ? 'All schedules are paused.' : 'No recurring crawls have been scheduled.'));
    return;
  }
  host.replaceChildren(el('strong', {}, upcoming.domain),
    el('p', { class: 'muted' }, `${upcoming.intervalHours === 24 ? 'Daily' : 'Weekly'} · `,
      el('time', { datetime: upcoming.nextAt }, formatDate(upcoming.nextAt))));
}

function runCard(host, run) {
  if (!run?.runId) {
    host.replaceChildren(el('p', { class: 'muted' }, 'No audit is running.'));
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
  const next = el('div', { class: 'overview-operational' });
  const activity = el('div', { class: 'overview-operational', role: 'status' });
  const reports = el('div', { class: 'overview-report-body' });
  main.replaceChildren(pageHeader({ title: 'Overview', description: 'Review recent audits and track changes across your sites.' }),
    el('dl', { class: 'overview-counts' },
      el('div', {}, el('dt', {}, icon('sites', 19), 'Audited sites'), activeSites),
      el('div', {}, el('dt', {}, icon('reports', 19), 'Saved audits'), savedReports),
      el('div', {}, el('dt', {}, icon('schedule', 19), 'Active schedules'), activeSchedules)),
    el('div', { class: 'overview-board' }, health,
      el('aside', { class: 'panel overview-operations', 'aria-labelledby': 'operations-title' },
        el('header', {}, el('h2', { id: 'operations-title' }, 'Operations')),
        el('section', {}, el('h3', {}, 'Latest activity'), activity),
        el('section', {}, el('h3', {}, 'Next scheduled crawl'), next, detailLink('/schedules', 'Manage schedules')))),
    el('section', { class: 'panel overview-reports', 'aria-labelledby': 'recent-audits-title' },
      el('header', {}, el('h2', { id: 'recent-audits-title' }, 'Recent audits'), detailLink('/history', 'All reports')),
      reports));

  let generation = 0;
  let latest;
  let activityKey;
  let outcome;

  function showError(host, title, action) {
    const message = el('p', { role: 'alert' }, title);
    const retry = el('button', { type: 'button', onClick: action }, 'Retry');
    host.replaceChildren(el('div', { class: 'overview-feedback' }, message, retry));
  }

  async function loadDomains() {
    try {
      const domains = await api('/api/domains');
      activeSites.textContent = domains.length;
      savedReports.textContent = domains.reduce((sum, item) => sum + item.auditCount, 0);
    } catch {
      activeSites.textContent = '—';
      savedReports.textContent = '—';
    }
  }

  async function loadSchedules() {
    if (!next.hasChildNodes()) next.append(el('p', { class: 'muted', role: 'status' }, 'Loading schedules…'));
    try {
      const schedules = await api('/api/schedules');
      activeSchedules.textContent = schedules.filter((item) => item.enabled).length;
      scheduledCard(next, schedules);
    } catch {
      activeSchedules.textContent = '—';
      showError(next, 'Could not load schedules.', loadSchedules);
    }
  }

  async function loadReports() {
    const request = ++generation;
    if (!reports.hasChildNodes()) reports.append(el('p', { class: 'overview-feedback muted', role: 'status' }, 'Loading saved audits…'));
    if (!health.hasChildNodes()) health.append(el('p', { class: 'overview-feedback', role: 'status' }, 'Loading latest audit…'));
    try {
      const rows = await api('/api/audits?limit=6');
      const audit = rows.find((row) => row.source !== 'validation')
        ?? (rows.length ? (await api('/api/audits?limit=1&includeValidation=false'))[0] : null);
      if (request !== generation) return;
      const identity = JSON.stringify([rows, audit]);
      if (identity === latest) return;
      latest = identity;
      if (!rows.length) {
        health.replaceChildren(quickStart());
        reports.replaceChildren(emptyState('No saved audits yet', 'New reports appear here when you save an audit.'));
        return;
      }
      const focus = reports.contains(document.activeElement) ? document.activeElement.getAttribute('href') : null;
      reports.replaceChildren(renderTable(rows));
      if (focus) [...reports.querySelectorAll('a')].find((item) => item.getAttribute('href') === focus)?.focus({ preventScroll: true });
      if (!audit) {
        health.replaceChildren(quickStart());
        return;
      }
      const trend = el('div', { class: 'health-plot' });
      const withheld = scoreHeadlineWithheld(audit);
      const score = !withheld && Number.isFinite(audit.overallScore)
        ? el('p', { class: 'health-score' }, el('strong', {}, audit.overallScore), el('span', {}, ' / 100'))
        : el('p', {}, withheld ? 'Insufficient evidence' : 'No score');
      health.replaceChildren(el('div', { class: 'health-current' },
        el('h2', {}, 'Latest saved audit'),
        el('p', { class: 'health-domain' }, audit.startUrl || audit.domain),
        score,
        el('p', { class: 'health-date' }, formatDate(audit.startedAt),
          Number.isFinite(audit.pagesAudited) && ` · ${audit.pagesAudited} ${audit.pagesAudited === 1 ? 'page' : 'pages'}`,
          ' · ' + scoringModelLabel(audit.scoringVersion, audit.scoringPolicyRevision),
          !withheld && audit.scoreState === 'incomplete' && Number.isFinite(audit.overallScore) ? ' · Provisional score' : null),
        el('div', { class: 'row health-actions' },
          el('a', { class: 'button health-action', href: reportHref(audit.auditId) }, 'Open report', icon('arrow', 17)),
          (audit.failedCount > 0 || audit.warningCount > 0) && detailLink(reportHref(audit.auditId) + '#fix-queue', 'Review fixes'))), trend);
      try {
        const points = await api(domainTrendPath(audit.domain, 8));
        if (!trend.isConnected) return;
        const measured = latestModelHistory(points).filter(({ score }) => Number.isFinite(score));
        if (measured.length) trend.replaceChildren(healthChart(measured));
        else trend.replaceChildren(el('p', {}, 'No score history is available.'));
      } catch {
        if (trend.isConnected) trend.replaceChildren(el('p', {}, 'Score history is unavailable.'));
      }
    } catch {
      if (request !== generation || latest) return;
      showError(reports, 'Could not load saved audits.', loadReports);
      showError(health, 'Could not open the latest report.', loadReports);
    }
  }

  const refresh = () => { loadDomains(); loadReports(); loadSchedules(); };
  refresh();
  subscribeRun((run) => {
    const key = JSON.stringify([run?.runId, run?.status, run?.auditId, run?.activity, run?.pages?.completed]);
    if (key !== activityKey) {
      activityKey = key;
      const retainFocus = activity.contains(document.activeElement);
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
  main.querySelector('.page-header').append(el('div', { class: 'page-actions overview-mobile-action' }, addAudit()));
}
