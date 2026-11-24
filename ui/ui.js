'use strict';

const byId = (id) => document.getElementById(id);
const sections = ['start', 'report', 'history'];
const statusNames = new Map([
  ['fail', 'Failed'],
  ['warn', 'Warning'],
  ['pass', 'Passed'],
  ['not-measured', 'Not measured'],
]);

function node(tag, content, className) {
  const element = document.createElement(tag);
  if (content !== undefined) element.textContent = content;
  if (className) element.className = className;
  return element;
}

async function api(path, options) {
  const response = await fetch(path, { cache: 'no-store', ...options });
  if (response.status === 204) return null;
  const data = await response.json();
  if (!response.ok) throw new Error(data.error?.message ?? `Request failed (HTTP ${response.status}).`);
  return data;
}

function show(section) {
  for (const name of sections) byId(name).hidden = name !== section;
  for (const link of document.querySelectorAll('[data-tab]')) {
    if (link.dataset.tab === (section === 'history' ? 'history' : 'run')) {
      link.setAttribute('aria-current', 'page');
    } else {
      link.removeAttribute('aria-current');
    }
  }
}

function error(message = '') {
  byId('error').textContent = message;
  byId('error').hidden = !message;
}

let tracking = false;
let report = null;
let reportMetadata = {};
let historyOffset = 0;
const historyPageSize = 30;

function progressText(run) {
  const completed = run.pages?.completed ?? 0;
  if (run.phase === 'crawling') {
    return `Crawling · ${run.crawl?.crawled ?? completed} pages collected`;
  }
  return completed ? `Checking pages · ${completed} completed` : 'Checking the website…';
}

function setBusy(busy) {
  byId('audit-form').querySelector('button[type="submit"]').disabled = busy;
  byId('activity').hidden = !busy;
  byId('stop').disabled = !busy;
}

function runPath(id) {
  return `/api/runs/${encodeURIComponent(id)}`;
}

async function watchRun(id) {
  if (tracking) return;
  tracking = true;
  setBusy(true);
  byId('progress').textContent = 'Starting audit…';
  try {
    while (true) {
      const run = await api(runPath(id));
      if (run.status === 'complete') {
        const path = run.auditId
          ? `/audits/${encodeURIComponent(run.auditId)}`
          : `/runs/${encodeURIComponent(id)}`;
        location.assign(path);
        return;
      }
      if (run.status === 'cancelled') {
        error('Audit cancelled.');
        return;
      }
      if (run.status === 'error') throw new Error(run.error?.message ?? 'Audit failed.');
      byId('progress').textContent = progressText(run);
      await new Promise((resolve) => setTimeout(resolve, 400));
    }
  } finally {
    tracking = false;
    setBusy(false);
  }
}

function renderFindings() {
  const parent = byId('findings');
  const filter = byId('status-filter').value;
  const fragment = document.createDocumentFragment();
  for (const category of report.categoryResults ?? []) {
    const rows = (category.results ?? []).filter((row) =>
      filter === 'all' || (filter === 'issues' ? ['fail', 'warn'].includes(row.status) : row.status === filter)
    );
    if (rows.length === 0) continue;
    const section = node('details', undefined, 'panel category');
    section.open = true;
    section.append(node('summary', `${category.categoryName ?? category.categoryId} · ${rows.length} shown`));
    for (const row of rows) {
      const finding = node('details', undefined, 'finding');
      const title = node('summary');
      title.append(node('span', statusNames.get(row.status) ?? row.status, `tag ${row.status}`));
      const metadata = reportMetadata[row.ruleId];
      title.append(document.createTextNode(row.ruleName ?? metadata?.name ?? row.ruleId));
      finding.append(title, node('p', row.message ?? ''));
      const recommendation = row.details?.recommendation ?? metadata?.fix;
      if (recommendation && row.status !== 'pass') {
        finding.append(node('p', recommendation, 'muted'));
      }
      if (row.reason) finding.append(node('p', row.reason, 'muted'));
      if (row.details && Object.keys(row.details).length) {
        const evidence = JSON.stringify(row.details, null, 2);
        finding.append(node('pre', evidence.length <= 20000
          ? evidence
          : `${evidence.slice(0, 20000)}\n… Full evidence is available in the JSON export.`));
      }
      section.append(finding);
    }
    fragment.append(section);
  }
  if (!fragment.childNodes.length) fragment.append(node('p', 'No findings match this filter.', 'muted'));
  parent.replaceChildren(fragment);
}

function showReport(detail, base, retained) {
  report = detail.result;
  reportMetadata = detail.ruleMetadata ?? {};
  const groups = report.categoryResults ?? [];
  const entries = groups.flatMap((group) => group.results ?? []);
  const count = (status) => entries.filter((entry) => entry.status === status).length;
  byId('report-url').textContent = report.url ?? detail.audit?.startUrl ?? '';
  byId('score').textContent = `${report.overallScore ?? '—'} / 100`;
  byId('pages').textContent = report.crawledPages ?? detail.audit?.pagesAudited ?? '—';
  byId('failures').textContent = count('fail');
  byId('warnings').textContent = count('warn');
  const coverage = report.coverage;
  byId('coverage').hidden = coverage?.measured == null || coverage?.attempted == null;
  if (!byId('coverage').hidden) {
    byId('coverage').textContent = `Coverage: ${coverage.measured} of ${coverage.attempted} attempted pages measured.`;
  }
  byId('repeat').href = `/run?${new URLSearchParams({ url: byId('report-url').textContent })}`;
  byId('save-result').hidden = !retained;
  byId('save-result').onclick = async () => {
    const button = byId('save-result');
    button.disabled = true;
    error();
    try {
      const saved = await api(`${base}/save`, { method: 'POST' });
      location.assign(`/audits/${encodeURIComponent(saved.auditId)}`);
    } catch (failure) {
      error(failure.message);
      button.disabled = false;
    }
  };
  const exports = byId('export-links');
  exports.replaceChildren();
  for (const [label, format] of [['HTML', 'html'], ['JSON', 'json'], ['Markdown', 'markdown'], ['LLM', 'llm']]) {
    const link = node('a', label);
    link.href = `${base}/export?format=${format}`;
    exports.append(link);
  }
  renderFindings();
  show('report');
}

async function loadHistory() {
  const button = byId('more-history');
  button.disabled = true;
  try {
    const rows = await api(`/api/audits?limit=${historyPageSize}&offset=${historyOffset}`);
    if (historyOffset === 0 && !rows.length) {
      byId('history-items').append(node('p', 'No audits saved yet.'));
    }
    for (const row of rows) {
      const item = node('div', undefined, 'history-item');
      const info = node('div');
      const link = node('a', row.startUrl ?? row.domain ?? 'Saved audit');
      link.href = `/audits/${encodeURIComponent(row.auditId)}`;
      info.append(link, node('small', row.startedAt ? new Date(row.startedAt).toLocaleString() : ''));
      item.append(info, node('strong', `${row.overallScore ?? '—'} / 100`));
      byId('history-items').append(item);
    }
    historyOffset += rows.length;
    button.hidden = rows.length < historyPageSize;
  } finally {
    button.disabled = false;
  }
}

byId('crawl').addEventListener('change', () => {
  byId('page-limit').hidden = !byId('crawl').checked;
});
byId('audit-form').addEventListener('submit', async (event) => {
  event.preventDefault();
  if (tracking) return;
  error();
  const submit = event.submitter;
  submit.disabled = true;
  const options = {
    url: byId('address').value.trim(),
    crawl: byId('crawl').checked,
    measureCwv: byId('render').checked,
    save: byId('save').checked,
  };
  if (options.crawl) options.maxPages = byId('max-pages').valueAsNumber;
  try {
    const { runId } = await api('/api/runs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(options),
    });
    await watchRun(runId);
  } catch (failure) {
    error(failure.message);
  } finally {
    submit.disabled = false;
  }
});
byId('stop').addEventListener('click', async () => {
  const button = byId('stop');
  button.disabled = true;
  try {
    await api('/api/runs/current', { method: 'DELETE' });
  } catch (failure) {
    error(failure.message);
    button.disabled = false;
  }
});
byId('status-filter').addEventListener('change', renderFindings);
byId('more-history').addEventListener('click', () => loadHistory().catch((failure) => error(failure.message)));

async function initialize() {
  const path = location.pathname;
  if (path === '/history') {
    show('history');
    await loadHistory();
    return;
  }
  const match = path.match(/^\/(audits|runs)\/([a-z0-9-]+)\/?$/);
  if (match) {
    const retained = match[1] === 'runs';
    const base = `/api/${match[1]}/${match[2]}`;
    showReport(await api(retained ? `${base}/result` : base), base, retained);
    return;
  }
  show('start');
  byId('address').value = new URLSearchParams(location.search).get('url') ?? '';
  const info = await api('/api/info');
  byId('render-option').hidden = !info.capabilities?.browserRender;
  const current = await api('/api/runs/current');
  if (current.run?.runId) await watchRun(current.run.runId);
}
initialize().catch((failure) => error(failure.message));
