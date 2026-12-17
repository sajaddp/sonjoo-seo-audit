import { api, boundLabel, conservativeScoreBounds, domainTrendPath, el, formatDate, historyScoreNote, icon, latestModelHistory, pageHeader, provisionalScore, repairName, reportHref, scoringModelLabel, table } from './core.js';
import { subscribeRun } from './live.js';

const addAudit = () => el('a', { class: 'button primary', href: '/run' }, icon('plus', 17), 'New audit');
const detailLink = (href, label) => el('a', { class: 'inline-action', href }, label, icon('arrow', 16));
const reportTitle = (audit) => audit.startUrl || audit.domain || 'Saved audit';

function renderTable(rows) {
  return table(['Website', 'Date', 'Pages', 'Score'], rows.map((audit) => {
    const time = el('time', { datetime: audit.startedAt }, formatDate(audit.startedAt));
    const validation = audit.source === 'validation';
    return [
      el('div', {},
        el('a', { href: reportHref(audit.auditId) + (validation ? '#fix-validation' : '') }, reportTitle(audit)),
        el('small', { class: 'overview-pages muted' }, audit.pagesAudited + (audit.pagesAudited === 1 ? ' page' : ' pages')),
        (validation || audit.source === 'schedule') && el('span', { class: 'overview-origin muted' }, validation ? 'Fix validation' : 'Scheduled crawl')),
      time,
      audit.pagesAudited,
      el('div', {}, el('strong', { class: 'overview-result' }, validation ? 'Scoped'
        : historyScoreNote(audit) ?? (audit.overallScore == null ? 'No score' : `${audit.overallScore} / 100`)),
      !validation && el('small', { class: 'overview-origin muted' }, scoringModelLabel(audit.scoringVersion))),
    ];
  }), { label: 'Recent audit reports' });
}

function quickStart() {
  return el('div', { class: 'health-empty' },
    el('div', { class: 'empty-icon', 'aria-hidden': 'true' }, icon('sites', 26)),
    el('h2', {}, 'Audit your first site'),
    el('p', {}, 'Enter a website you have permission to check. You can review the settings before the audit starts.'),
    el('form', { class: 'health-first-form', method: 'get', action: '/run' },
      el('label', { class: 'field' }, el('span', { class: 'label' }, 'Website URL'),
        el('input', { name: 'url', type: 'text', placeholder: 'example.com', inputmode: 'url', autocomplete: 'url', required: true })),
      el('button', { type: 'submit' }, 'Set up audit', icon('arrow', 17))),
    detailLink('/run?mode=list', 'Use a URL list instead'));
}

function firstSteps() {
  return el('div', { class: 'overview-guide' },
    el('h2', {}, 'What happens next?'),
    el('ol', {},
      el('li', {}, 'Choose Single page for a quick check or crawl the site to follow its links.'),
      el('li', {}, 'Run the audit to find issues.'),
      el('li', {}, 'Open a fix to see what happened and how to check your changes.')));
}

async function priorities(host, audit) {
  const href = reportHref(audit.auditId);
  const items = el('div', { role: 'status' }, 'Looking for fixes…');
  host.replaceChildren(el('h2', {}, 'Start with these fixes'), items, detailLink(href + '#fix-queue', 'Review fixes'));
  try {
    const fixes = await api('/api' + href + '?view=priorities');
    if (!host.isConnected) return;
    if (fixes.length) {
      items.replaceChildren(el('ol', {}, fixes.map(fix => el('li', {},
        el('a', { href: href + '#fix-' + encodeURIComponent(fix.ruleId) }, repairName(fix))))));
    } else {
      host.replaceChildren(el('h2', {}, 'Review your findings'),
        el('p', { class: 'muted' }, 'No fixes were prioritized. Check what the audit measured and which checks it skipped.'),
        detailLink(href + '#report-findings', 'Open findings'));
    }
  } catch {
    items.textContent = 'Could not load suggestions. Open the fix queue to review the report.';
  }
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
    left + i / (points.length - 1) * range,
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
  svg.append(make('polyline', { class: 'plot-series', points: pointsXY.map(pair => pair.join(',')).join(' ') }));
  for (const [x, y] of pointsXY) svg.append(make('circle', { class: 'plot-point', cx: x, cy: y, r: 4 }));
  const formatDay = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' });
  const day = (value) => Number.isFinite(Date.parse(value)) ? formatDay.format(new Date(value)) : '';
  const first = day(points[0].date);
  const last = day(points.at(-1).date);
  return el('figure', { class: 'health-chart' },
    el('figcaption', {}, `Recorded scores from ${points.length} audits`),
    svg,
    el('div', { class: 'chart-dates', 'aria-hidden': 'true' }, first, last !== first && el('span', {}, last)),
    el('p', { class: 'health-chart-note' }, 'Scope and settings can differ between audits.'),
    el('ol', { class: 'sr-only', 'aria-label': 'Audit scores oldest to newest' }, points.map((point) =>
      el('li', {}, `${formatDate(point.date)} · ${point.score} out of 100`))));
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
  const next = el('div', { class: 'overview-operational' });
  const activity = el('div', { class: 'overview-operational', role: 'status' });
  const reports = el('div', { class: 'overview-report-body' });
  const site = el('select', { 'aria-label': 'Filter audits by site', hidden: true, onchange: () => {
    latest = null;
    loadReports();
  } });
  const allReports = detailLink('/history', 'All reports');
  const suggestions = el('aside', { class: 'panel overview-suggestions' });
  const counts = el('dl', { class: 'overview-counts', 'aria-label': 'All sites', hidden: true },
    el('div', {}, el('dt', {}, icon('sites', 19), 'Audited sites'), activeSites),
    el('div', {}, el('dt', {}, icon('reports', 19), 'Saved audits'), savedReports),
    el('div', {}, el('dt', {}, icon('schedule', 19), 'Active schedules'), activeSchedules));
  const recent = el('section', { class: 'panel overview-reports', 'aria-labelledby': 'recent-audits-title', hidden: true },
    el('header', {}, el('h2', { id: 'recent-audits-title' }, 'Recent audits'), allReports), reports);
  const operations = el('aside', { class: 'panel overview-operations', 'aria-label': 'Operations' },
    el('section', { hidden: true }, el('h2', {}, 'Latest activity'), activity),
    el('section', { hidden: true }, el('h2', {}, 'Next scheduled crawl'), next, detailLink('/schedules', 'Manage schedules')));
  main.replaceChildren(pageHeader({ title: 'Overview', actions: [site, el('div', { class: 'overview-mobile-action' }, addAudit())] }),
    el('div', { class: 'overview-board' }, health, suggestions), counts, recent, operations);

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
      const selected = site.value;
      if (domains.length !== site.options.length - 1 || domains.some((item, i) => item.domain !== site.options[i + 1].value)) {
        site.replaceChildren(new Option('All sites', ''), ...domains.map(item => new Option(item.domain, item.domain)));
        site.hidden = domains.length < 2;
        if (selected && !site.hidden && domains.some(item => item.domain === selected)) site.value = selected;
        else if (selected) site.onchange();
      }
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
      if (!audit) {
        health.replaceChildren(quickStart());
        suggestions.replaceChildren(firstSteps());
        return;
      }
      const trend = el('div', { class: 'health-plot' });
      const scoreNote = historyScoreNote(audit);
      const bounds = conservativeScoreBounds(audit);
      const measured = !scoreNote && Number.isFinite(audit.overallScore);
      const score = measured || bounds ? el('div', {},
        el('p', { class: 'health-score' },
          bounds && el('span', { class: 'health-label' }, 'Conservative lower bound'),
          el('strong', {}, bounds?.lower ?? audit.overallScore), el('span', {}, ' / 100')),
        bounds && el('p', { class: 'health-range' },
          boundLabel(audit, bounds), ` · Possible range ${bounds.lower}–${bounds.upper}`))
        : el('p', {}, scoreNote ?? 'No score');
      const fixes = el('div', { class: 'overview-priorities' });
      suggestions.replaceChildren(fixes);
      priorities(fixes, audit);
      const compare = detailLink(reportHref(audit.auditId) + '#audit-comparison', 'Compare audits');
      compare.hidden = true;
      health.replaceChildren(el('div', { class: 'health-current' },
        el('h2', {}, 'Latest saved audit'),
        el('p', { class: 'health-domain' }, audit.startUrl || audit.domain),
        score,
        el('p', { class: 'health-date' }, formatDate(audit.startedAt),
          Number.isFinite(audit.pagesAudited) && ` · ${audit.pagesAudited} ${audit.pagesAudited === 1 ? 'page' : 'pages'}`,
          ' · ' + scoringModelLabel(audit.scoringVersion)),
        el('div', { class: 'row health-actions' },
          el('a', { class: 'button health-action', href: reportHref(audit.auditId) }, 'Open report', icon('arrow', 17)),
          compare)), trend);
      try {
        const points = await api(domainTrendPath(audit.domain, 8));
        if (!trend.isConnected) return;
        compare.hidden = points.length < 2;
        const eligible = latestModelHistory(points).filter(point => !historyScoreNote(point) && Number.isFinite(point.score));
        if (eligible.length > 1) trend.replaceChildren(healthChart(eligible));
        else trend.replaceChildren(el('p', {}, provisionalScore(audit)
          ? 'This score is provisional. The trend needs two comparable scores from the same model.'
          : 'The trend appears after two comparable scores for this site using the same scoring model.'));
      } catch {
        if (trend.isConnected) trend.replaceChildren(el('p', {}, 'Score history is unavailable.'));
      }
    } catch {
      if (request !== generation || latest) return;
      suggestions.replaceChildren();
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
      activity.parentElement.hidden = !run?.runId;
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
