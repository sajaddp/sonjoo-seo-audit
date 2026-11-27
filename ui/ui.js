'use strict';

const byId = (id) => document.getElementById(id);
const sections = ['start', 'report', 'history', 'report-unavailable'];
const statusNames = new Map([
  ['fail', 'Failed'],
  ['warn', 'Warning'],
  ['pass', 'Passed'],
  ['not-measured', 'Not measured'],
  ['advisory', 'Advisory'],
]);
const reportStatus = (row) => row.advisory && row.status !== 'not-measured' ? 'advisory' : row.status;
const unmeasuredReasons = new Map([
  ['needs-render', 'Browser rendering required'],
  ['needs-crawl', 'Crawl required'],
  ['manual-review', 'Manual review required'],
  ['could-not-verify', 'Could not verify'],
  ['not-applicable', 'Does not apply to the page'],
  ['not-compared', 'No comparison available'],
  ['unsupported', 'Unsupported by this audit'],
  ['unspecified', 'Reason unavailable'],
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
  if (!response.ok) {
    const failure = new Error(data.error?.message ?? `Request failed (HTTP ${response.status}).`);
    failure.status = response.status;
    failure.code = data.error?.code;
    failure.hint = data.error?.hint;
    failure.details = data.error?.details;
    throw failure;
  }
  return data;
}

function show(section) {
  for (const name of sections) byId(name).hidden = name !== section;
  for (const link of document.querySelectorAll('[data-tab]')) {
    if (link.dataset.tab === (section === 'start' ? 'run' : 'history')) {
      link.setAttribute('aria-current', section === 'start' || section === 'history' ? 'page' : 'location');
    } else {
      link.removeAttribute('aria-current');
    }
  }
}

function error(message = '') {
  byId('error').textContent = message;
  byId('error').hidden = !message;
}

function auditError(message = '', field = null) {
  const feedback = byId('audit-feedback');
  for (const invalid of byId('audit-form').querySelectorAll('[aria-errormessage="audit-feedback"]')) {
    invalid.removeAttribute('aria-invalid');
    invalid.removeAttribute('aria-errormessage');
  }
  feedback.textContent = message;
  feedback.hidden = !message;
  if (!message) return;
  if (field) {
    field.setAttribute('aria-invalid', 'true');
    field.setAttribute('aria-errormessage', feedback.id);
  }
  (field ?? feedback).focus();
}

function websiteAddress(value) {
  if (!value || /^[/?#]|[\t\r\n\\]/u.test(value)) return null;
  const explicit = /^[a-z][a-z\d+.-]*:\/\//i.test(value);
  const authority = value.split(/[/?#]/, 1)[0];
  if (!explicit && !authority.includes('.') && !authority.startsWith('[') && !/^localhost(?::\d+)?$/i.test(authority)) return null;
  try {
    const url = new URL(explicit ? value : `https://${value}`);
    if (!['http:', 'https:'].includes(url.protocol) || !url.hostname || url.username || url.password) return null;
    return url.href;
  } catch {
    return null;
  }
}

let tracking = false;
let reportGroups = [];
let reportBase = '';
let categoryNames = new Map();
let historyOffset = 0;
const historyPageSize = 30;

function progressText(run) {
  if (run.activity) return run.activity;
  const completed = run.pages?.completed ?? 0;
  if (run.phase === 'crawling') {
    if (run.crawlEvent?.event === 'waiting') {
      const seconds = Math.ceil(run.crawlEvent.waitMs / 1000);
      return `Crawling · waiting ${seconds}s to retry after HTTP ${run.crawlEvent.status}`;
    }
    const crawled = run.crawl?.crawled ?? completed;
    return `Crawling · ${crawled} ${crawled === 1 ? 'page' : 'pages'} collected`;
  }
  const total = run.pages?.total;
  return total ? `Checking pages · ${completed} of ${total} completed` : 'Checking the website…';
}

function setBusy(busy) {
  byId('run-audit').disabled = busy;
  byId('activity').hidden = !busy;
  byId('stop').hidden = !busy;
  byId('stop').disabled = true;
  if (busy) byId('progress').textContent = 'Starting audit…';
}

function runPath(id) {
  return `/api/runs/${encodeURIComponent(id)}`;
}

const completedReportKey = 'sonjoo-completed-report';

function takeCompletedReport(path) {
  try {
    if (sessionStorage.getItem(completedReportKey) !== path) return false;
    sessionStorage.removeItem(completedReportKey);
    return true;
  } catch {
    return false;
  }
}

async function watchRun(id) {
  if (tracking) return;
  tracking = true;
  setBusy(true);
  byId('stop').disabled = false;
  let cancelled = false;
  try {
    while (true) {
      const run = await api(runPath(id));
      if (run.status === 'complete') {
        const path = run.auditId
          ? `/audits/${encodeURIComponent(run.auditId)}`
          : `/runs/${encodeURIComponent(id)}`;
        if (run.source !== 'schedule') {
          try {
            sessionStorage.setItem(completedReportKey, path);
          } catch {
            // The report is available when browser storage is blocked.
          }
        }
        location.assign(path);
        return;
      }
      if (run.status === 'cancelled') {
        cancelled = true;
        return;
      }
      if (run.status === 'error') {
        const recovery = {
          'http-error': 'Check the address or try the site’s home page.',
          'non-html': 'Enter the address of a web page.',
          timeout: 'Try again, increase Request timeout in Advanced settings, or audit a single page.',
          'rate-limited': 'Try again later or lower Crawl concurrency in Advanced settings.',
        };
        throw new Error([run.error?.message ?? 'Audit failed.',
          recovery[run.error?.code] ?? run.error?.hint].filter(Boolean).join(' '));
      }
      const message = byId('stop').disabled ? 'Cancelling audit…' : progressText(run);
      if (byId('progress').textContent !== message) byId('progress').textContent = message;
      await new Promise((resolve) => setTimeout(resolve, 400));
    }
  } finally {
    tracking = false;
    setBusy(false);
    if (cancelled) {
      byId('activity').hidden = false;
      byId('progress').textContent = 'Audit cancelled. You can run another audit.';
      byId('run-audit').focus();
    }
  }
}

const severityOrder = new Map([['fail', 0], ['warn', 1], ['not-measured', 2], ['pass', 3]]);

function compareFindings(a, b) {
  return (severityOrder.get(a.row.status) ?? 4) - (severityOrder.get(b.row.status) ?? 4)
    || (b.row.priority ?? 0) - (a.row.priority ?? 0);
}

function dateElement(value) {
  if (!value || Number.isNaN(Date.parse(value))) return null;
  const label = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
  const time = node('time', label.format(new Date(value)));
  time.dateTime = value;
  return time;
}

function pageAddress(value) {
  if (!value) return node('span', 'Page address unavailable');
  try {
    const address = new URL(value);
    if (['http:', 'https:'].includes(address.protocol) && !address.username && !address.password) {
      const link = node('a', value);
      link.href = address.href;
      return link;
    }
  } catch {
    // An older report may contain a relative page address.
  }
  return node('span', value);
}

function pageResult(page) {
  const item = node('li', undefined, 'page-result');
  const status = reportStatus(page);
  item.append(
    pageAddress(page.pageUrl),
    node('span', statusNames.get(status) ?? status, `tag ${status}`),
  );
  if (page.message) item.append(node('p', page.message));
  addEvidence(item, page.details);
  return item;
}

function addPageResults(content, row) {
  const examples = (row.samplePages ?? []).filter((page) => page.pageUrl);
  const total = row.totalPages ?? examples.length;
  if (!total) return;
  const list = node('ul', undefined, 'page-results');
  list.setAttribute('role', 'list');
  const heading = node('p', examples.length >= total ? 'Page results' : 'Example pages', 'finding-label');
  list.append(...examples.map(pageResult));
  content.append(heading, list);

  if (examples.length >= total) return;
  const button = node('button', `Show all ${total} page results`, 'page-button');
  button.type = 'button';
  const notice = node('p', undefined, 'page-notice');
  notice.setAttribute('role', 'status');
  content.append(button, notice);
  let offset = 0;
  button.onclick = async () => {
    button.disabled = true;
    notice.textContent = 'Loading page results…';
    try {
      const result = await api(`${reportBase}/rules/${encodeURIComponent(row.ruleId)}/pages?limit=25&offset=${offset}`);
      if (offset === 0) list.replaceChildren();
      list.append(...result.pages.map(pageResult));
      offset += result.pages.length;
      heading.textContent = 'Page results';
      notice.textContent = `${offset} of ${result.total} page results loaded.`;
      if (offset >= result.total) {
        button.remove();
        notice.tabIndex = -1;
        notice.focus();
      } else {
        button.textContent = 'Load more page results';
      }
    } catch (failure) {
      notice.textContent = failure.message;
    } finally {
      button.disabled = false;
    }
  };
}

function buildFinding({ row, name, metadata }) {
  const finding = node('details', undefined, 'finding');
  finding.id = `finding-${row.ruleId}`;
  const title = node('summary');
  const status = reportStatus(row);
  title.append(
    node('span', statusNames.get(status) ?? status, `tag ${status}`),
    node('span', name, 'finding-name'),
  );
  if (row.affectedPages > 0) {
    const pages = row.affectedPages === 1 ? 'page' : 'pages';
    title.append(node('span', `${row.affectedPages} ${pages} affected`, 'affected-pages'));
  }
  finding.append(title);
  finding.addEventListener('toggle', () => {
    if (!finding.open || finding.childElementCount > 1) return;
    const content = node('div', undefined, 'finding-content');
    content.append(node('p', row.message ?? ''));
    if (reportBase.startsWith('/api/audits/')) {
      const direct = node('a', 'Link to this finding');
      direct.href = '#' + finding.id;
      content.append(direct);
    }
    const recommendation = row.details?.recommendation ?? row.details?.suggestion ?? metadata?.fix;
    if (recommendation && row.status !== 'pass') {
      content.append(node('p', 'How to fix it', 'finding-label'), node('p', recommendation));
    }
    if (row.reason) content.append(node('p', row.reason, 'muted'));
    addEvidence(content, row.details);
    addPageResults(content, row);
    if (row.details && Object.keys(row.details).length) {
      const evidence = node('details', undefined, 'evidence');
      evidence.append(node('summary', 'Technical evidence'));
      evidence.addEventListener('toggle', () => {
        if (!evidence.open || evidence.childElementCount > 1) return;
        const data = JSON.stringify(row.details, null, 2);
        const pre = node('pre', data.length <= 20000 ? data
          : `${data.slice(0, 20000)}\n… Full evidence is available in the JSON export.`);
        pre.tabIndex = 0;
        pre.setAttribute('aria-label', 'Technical evidence');
        evidence.append(pre);
      });
      content.append(evidence);
    }
    finding.append(content);
  });
  return finding;
}

function renderFindings() {
  const status = byId('status-filter').value;
  const category = byId('category-filter').value;
  const query = searchText(byId('finding-search').value.trim());
  const matching = reportGroups
    .filter((group) => !category || group.id === category)
    .map((group) => ({
      ...group,
      rows: group.rows.filter(({ row, search }) => (
        (!query || search.includes(query)) &&
        (status === 'all' || (status === 'issues' ? ['fail', 'warn'].includes(reportStatus(row)) : reportStatus(row) === status))
      )),
    }))
    .filter((group) => group.rows.length)
    .sort((a, b) => compareFindings(a.rows[0], b.rows[0]));
  const count = matching.reduce((total, group) => total + group.rows.length, 0);
  const total = reportGroups.reduce((sum, group) => sum + group.rows.length, 0);
  byId('findings-count').textContent = `${count} of ${total} rules shown`;

  const fragment = document.createDocumentFragment();
  matching.forEach(({ name, rows }, index) => {
    const section = node('details', undefined, 'panel category');
    section.open = index === 0 || Boolean(query);
    const title = node('summary');
    title.append(node('span', name), node('span', `${rows.length} ${rows.length === 1 ? 'rule' : 'rules'}`, 'category-count'));
    section.append(title, ...rows.map(buildFinding));
    fragment.append(section);
  });
  if (!count) {
    const empty = node('div', undefined, 'panel empty');
    const reset = node('button', 'Show all findings');
    reset.type = 'button';
    reset.onclick = () => {
      byId('finding-search').value = '';
      byId('category-filter').value = '';
      byId('status-filter').value = 'all';
      renderFindings();
      byId('finding-search').focus();
    };
    empty.append(node('p', total ? 'No findings match these filters.' : 'There are no findings in this report.'));
    if (total) empty.append(reset);
    fragment.append(empty);
  }
  byId('findings').replaceChildren(fragment);
}

function reportState(state) {
  return ({ 'answer-found': 'Answer passage found', inconclusive: 'Inconclusive', unavailable: 'Unavailable' })[state] ?? '';
}

function addEvidence(container, details) {
  if (!details || !(details.pageType || Array.isArray(details.access) || details.direct?.state)) return;
  if (details.pageUrl) {
    const page = node('p', 'Page · ');
    page.append(pageAddress(details.pageUrl));
    container.append(page);
  }
  for (const [key, label] of [['pageType', 'Page type'], ['manualReview', 'Manual review'],
    ['credentialEvidence', 'Credentials'], ['googleSearchAiControl', 'Google Search AI control']]) {
    if (typeof details[key] === 'string') {
      container.append(node('p', label + ' · ' + details[key]));
    }
  }
  const signalLines = (details.pageType ? details.signals ?? [] : [])
    .map((signal) => typeof signal === 'string' ? signal : signal.type + ' · ' + signal.value);
  for (const signal of signalLines) container.append(node('p', signal));
  for (const source of details.sources ?? []) {
    const evidence = node('p', source.label ? source.label + ' · ' : '');
    evidence.append(pageAddress(source.url));
    container.append(evidence);
  }
  if (Array.isArray(details.access)) {
    const access = node('details');
    access.append(node('summary', 'Crawler access by provider'));
    const list = node('ul');
    for (const bot of details.access) {
      list.append(node('li', [bot.provider, bot.token, bot.purpose, bot.state, bot.directive ?? 'No matching directive'].join(' · ')));
    }
    access.append(list);
    container.append(access);
  }
  if (details.direct?.state) {
    container.append(node('p', 'Direct /llms.txt · ' + details.direct.state));
    for (const reference of details.references ?? []) {
      container.append(node('p', reference.reference + ' · ' + reference.state));
    }
  }
}

function showAeo(aeo) {
  const result = byId('aeo-result');
  byId('aeo-report').hidden = !aeo?.state;
  result.replaceChildren();
  if (!aeo?.state) return;
  const page = node('p', 'Page · ');
  page.append(pageAddress(aeo.evidenceUrl ?? aeo.pageUrl));
  result.append(node('p', aeo.question), page, node('strong', reportState(aeo.state)));
  if (aeo.passage) result.append(node('blockquote', aeo.passage));
  if (aeo.reason) result.append(node('p', aeo.reason));
  if (aeo.missing?.length) result.append(node('p', 'Missing terms · ' + aeo.missing.join(', ')));
  if (aeo.sources?.length) {
    const sources = node('ul');
    for (const source of aeo.sources) {
      const item = node('li', source.label ? source.label + ' · ' : '');
      item.append(pageAddress(source.url));
      sources.append(item);
    }
    result.append(sources);
  }
  result.append(node('p', aeo.method, 'muted'));
}

function showFixQueue(summary, cap) {
  const rows = summary?.fixQueue ?? [];
  const list = byId('fix-items');
  const losses = byId('fix-losses');
  const lossItems = byId('fix-loss-items');
  list.replaceChildren();
  lossItems.replaceChildren();
  byId('fix-count').textContent = rows.length;
  byId('fix-empty').hidden = rows.length !== 0;
  const capNote = byId('fix-cap');
  capNote.hidden = !cap;
  if (cap?.caps?.length) {
    capNote.textContent = 'A score cap is active at ' + cap.caps[0].ceiling +
      '/100. Other fixes may raise the uncapped score without changing the displayed score. ' + cap.caps[0].reason;
  }
  for (const row of summary?.lostPointsByCategory ?? []) {
    const item = node('li');
    item.append(node('span', row.categoryName), node('strong', row.estimatedPoints + ' pts'));
    lossItems.append(item);
  }
  losses.hidden = !lossItems.childElementCount;
  for (const [index, fix] of rows.entries()) {
    const item = node('li');
    item.dataset.ruleId = fix.ruleId;
    const detail = node('details');
    const statusName = statusNames.get(fix.status) ?? fix.status;
    const affected = fix.affectedUrls + (fix.affectedUrls === 1 ? ' affected URL' : ' affected URLs');
    const rank = [statusName, affected,
      fix.estimatedPoints + ' estimated points'].join(' · ');
    const heading = node('summary', undefined, 'fix-row');
    const order = node('span', String(index + 1).padStart(2, '0'), 'fix-rank');
    order.setAttribute('aria-hidden', 'true');
    const rule = node('span', undefined, 'fix-rule');
    const label = node('span', undefined, 'fix-label');
    label.append(node('strong', fix.ruleName));
    if (fix.categoryName) label.append(node('small', fix.categoryName));
    rule.append(label, node('span', statusName, 'tag ' + fix.status));
    heading.append(order, rule, node('span', affected, 'fix-affected'),
      node('span', fix.estimatedPoints + ' pts', 'fix-impact'));
    const body = node('div', undefined, 'fix-content');
    const recommendation = node('p', undefined, 'fix-recommendation');
    recommendation.append(node('strong', 'Suggested fix'), ' · ' + fix.recommendation);
    body.append(node('p', fix.evidence), recommendation);
    const button = node('button', 'Copy developer brief');
    button.type = 'button';
    const status = node('p');
    status.setAttribute('role', 'status');
    const brief = node('pre');
    brief.tabIndex = 0;
    brief.hidden = true;
    body.append(button, status, brief);
    detail.append(heading, body);
    button.onclick = async () => {
      button.disabled = true;
      try {
        const pages = new Map();
        let offset = 0;
        let total = 0;
        do {
          const data = await api(reportBase + '/rules/' + encodeURIComponent(fix.ruleId) + '/pages?status=issues&limit=200&offset=' + offset);
          for (const page of data.pages) pages.set(page.pageUrl, page);
          offset += data.pages.length;
          total = data.total;
          if (!data.pages.length) break;
        } while (offset < total);
        const lines = [fix.ruleName + ' (' + fix.ruleId + ')', rank, 'Evidence · ' + fix.evidence,
          'Suggested fix · ' + fix.recommendation, 'Affected URLs and evidence'];
        for (const [url, page] of pages) {
          lines.push(url + ' — ' + page.message);
          const evidence = node('div');
          addEvidence(evidence, page.details);
          for (const child of evidence.querySelectorAll('p, summary, li')) lines.push('  ' + child.textContent);
        }
        brief.textContent = lines.join('\n');
        brief.hidden = false;
        try {
          await navigator.clipboard.writeText(brief.textContent);
          status.textContent = 'Developer brief copied.';
        } catch {
          status.textContent = 'Select the developer brief below to copy it.';
        }
      } catch (failure) {
        status.textContent = failure.message;
      } finally {
        button.disabled = false;
      }
    };
    item.append(detail);
    list.append(item);
  }
  list.hidden = !rows.length;
  const pageSize = 6;
  const previous = byId('fix-previous');
  const next = byId('fix-next');
  const range = byId('fix-range');
  byId('fix-navigation').hidden = rows.length <= pageSize;
  let offset = 0;
  function showPage() {
    const end = Math.min(offset + pageSize, rows.length);
    [...list.children].forEach((item, index) => {
      item.hidden = index < offset || index >= end;
    });
    range.textContent = rows.length ? `${offset + 1}–${end} of ${rows.length} fixes` : '';
    previous.disabled = offset === 0;
    next.disabled = end === rows.length;
  }
  previous.onclick = () => { offset -= pageSize; showPage(); };
  next.onclick = () => { offset += pageSize; showPage(); };
  showPage();
}

function showReportSummary(report) {
  const coverage = report.ruleCoverage ?? {};
  const hasCoverage = Number.isFinite(coverage.catalogSize);
  byId('measurement-details').hidden = !hasCoverage;
  byId('rule-coverage').textContent = hasCoverage ? [coverage.catalogSize + ' catalog rules',
    coverage.selectedRules + ' selected', coverage.measuredResults + ' measured results',
    coverage.advisoryResults + ' advisory results', coverage.notMeasuredResults + ' not measured'].join(' · ') : '';
  const measures = [
    ['Measured', 'measured', coverage.measuredResults],
    ['Advisory', 'advisory', coverage.advisoryResults],
    ['Not measured', 'unmeasured', coverage.notMeasuredResults],
  ].filter(([, , count]) => Number.isFinite(count));
  const measurementStrip = byId('measurement-strip');
  const measurementLegend = byId('measurement-legend');
  measurementStrip.replaceChildren();
  measurementLegend.replaceChildren();
  for (const [label, type, count] of measures) {
    if (count > 0) {
      const segment = node('span', undefined, type);
      segment.style.flexGrow = count;
      measurementStrip.append(segment);
    }
    const entry = node('li', undefined, type);
    entry.append(node('strong', count.toLocaleString()), node('span', label));
    measurementLegend.append(entry);
  }
  byId('measurement').hidden = !measurementStrip.childElementCount;
  byId('coverage-inferred').hidden = !coverage.inferred;
  const reasons = byId('unmeasured-reasons');
  reasons.replaceChildren(...Object.entries(coverage.unmeasuredReasons ?? {}).map(([key, count]) => {
    const reason = node('li', (unmeasuredReasons.get(key) ?? key.replaceAll('-', ' ')) + ' · ' + count);
    reason.dataset.reason = key;
    return reason;
  }));
  reasons.hidden = !reasons.childElementCount;
  const focus = byId('focus-areas');
  focus.replaceChildren(...(report.reportSummary?.focusAreas ?? []).map((area) => {
    const item = node('li');
    const measured = area.state === 'measured' && Number.isFinite(area.score);
    item.append(node('span', area.name), node('strong', measured
      ? area.score + '/100' : area.state === 'not-selected' ? 'Not selected' : 'Not measured'));
    return item;
  }));
  focus.closest('section').hidden = !focus.childElementCount;
  showAeo(report.extras?.aeo);
  showFixQueue(report.reportSummary, report.scoreCap);
}

function searchText(value) {
  return value.toLocaleLowerCase().replace(/e[- ]+e[- ]+a[- ]+t/g, 'eeat');
}

function openFinding() {
  if (!location.hash.startsWith('#finding-')) return;
  const id = location.hash.slice(1);
  if (!reportGroups.some((group) => group.rows.some(({ row }) => `finding-${row.ruleId}` === id))) return;
  let finding = byId(id);
  if (!finding) {
    byId('status-filter').value = 'all';
    byId('category-filter').value = '';
    byId('finding-search').value = '';
    renderFindings();
    finding = byId(id);
  }
  finding.closest('.category').open = true;
  finding.open = true;
  finding.querySelector('summary').focus();
  finding.scrollIntoView({ block: 'start' });
}
function showReportLocation() {
  if (byId('report').hidden) return;
  const hash = location.hash;
  const target = hash.startsWith('#finding-') ? '#report-findings' : hash || '#report';
  const links = [...byId('report-rail').querySelectorAll('a')];
  for (const link of links) {
    const section = byId(link.hash.slice(1));
    link.hidden = section.hidden;
    if (link.hash === target && !link.hidden) link.setAttribute('aria-current', 'location');
    else link.removeAttribute('aria-current');
  }
  if (hash.startsWith('#finding-')) {
    openFinding();
  } else if (hash && links.some((link) => !link.hidden && link.hash === hash)) {
    const section = byId(hash.slice(1));
    if (section instanceof HTMLDetailsElement) section.open = true;
    const focus = section.querySelector(':scope > summary, :scope > header :is(h1, h2)') ?? section;
    focus.focus({ preventScroll: true });
    section.scrollIntoView({ block: 'start' });
  }
}
window.addEventListener('hashchange', showReportLocation);
byId('report-rail').addEventListener('click', (event) => {
  if (event.target.closest('a')?.hash === location.hash) showReportLocation();
});
const exportMenu = byId('exports');
const exportToggle = exportMenu.querySelector('summary');
exportMenu.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape' || !exportMenu.open) return;
  event.preventDefault();
  exportMenu.open = false;
  exportToggle.focus();
});
document.addEventListener('click', (event) => {
  if (exportMenu.open && !exportMenu.contains(event.target)) exportMenu.open = false;
});

function showReport(detail, base, retained) {
  const report = detail.result;
  const metadata = detail.ruleMetadata ?? {};
  const run = { ...detail.audit?.run, ...report.run };
  reportBase = base;
  showReportSummary(report);
  reportGroups = (report.categoryResults ?? []).map((category) => ({
    id: category.categoryId,
    name: category.categoryName ?? categoryNames.get(category.categoryId) ?? category.categoryId,
    rows: (category.results ?? []).map((row) => {
      const info = metadata[row.ruleId];
      const name = row.ruleName ?? info?.name ?? row.ruleId;
      const search = searchText([category.categoryId, categoryNames.get(category.categoryId), name, row.ruleId,
        row.message, row.details?.pageUrl, ...(row.samplePages ?? []).map((page) => page.pageUrl)].join(' '));
      return { row, name, metadata: info, search };
    }).sort(compareFindings),
  }));
  const entries = reportGroups.flatMap((group) => group.rows.map(({ row }) => row));
  const count = (status) => entries.filter((entry) => reportStatus(entry) === status).length;
  const categoryFilter = byId('category-filter');
  const sortedGroups = reportGroups.filter((group) => group.rows.length).sort((a, b) => a.name.localeCompare(b.name));
  for (const group of sortedGroups) categoryFilter.add(new Option(group.name, group.id));

  byId('report-url').textContent = report.url ?? detail.audit?.startUrl ?? '';
  const reportState = byId('report-state');
  reportState.textContent = retained ? 'Temporary report. Save it to keep it in Reports.' : 'Saved report';
  if (detail.audit?.source === 'schedule') reportState.textContent = 'Scheduled crawl';
  if (retained && detail.saveFailed) {
    reportState.textContent = 'Automatic save failed. Save again or export a copy.';
  }
  const date = dateElement(detail.audit?.completedAt ?? report.timestamp);
  if (!retained && date) reportState.append(document.createTextNode(' · '), date);
  byId('score').textContent = `${report.overallScore ?? '—'} / 100`;
  byId('pages').textContent = report.coverage?.measured ?? report.crawledPages ?? detail.audit?.pagesAudited ?? '—';
  byId('failures').textContent = count('fail');
  byId('warnings').textContent = count('warn');
  const coverage = report.coverage;
  const notes = [];
  if (coverage?.measured != null && coverage?.attempted != null) {
    notes.push(`${coverage.measured} of ${coverage.attempted} attempted pages checked`);
  }
  const unmeasured = count('not-measured');
  if (unmeasured) notes.push(`${unmeasured} ${unmeasured === 1 ? 'rule' : 'rules'} not\u00a0measured`);
  byId('coverage').textContent = notes.join(' · ');
  byId('coverage').hidden = !notes.length;

  const repeatOptions = new URLSearchParams({ url: byId('report-url').textContent });
  if (typeof run.crawl === 'boolean') repeatOptions.set('crawl', run.crawl);
  if (typeof run.measureCwv === 'boolean') repeatOptions.set('render', run.measureCwv);
  repeatOptions.set('save', run.save ?? !retained);
  if (run.question) repeatOptions.set('question', run.question);
  if (run.crawl && Number.isInteger(run.maxPages)) repeatOptions.set('maxPages', run.maxPages);
  for (const key of ['concurrency', 'timeout', 'maxDuration', 'mobile', 'simulateInteraction']) {
    if (run[key] != null) repeatOptions.set(key, run[key]);
  }
  if (report.extras?.crawlIndex?.scope?.mode === 'list') repeatOptions.set('fromList', base);
  byId('repeat').href = `/run?${repeatOptions}`;
  if (!retained && report.extras?.crawlIndex?.scope?.mode !== 'list') {
    mountScheduleForm(detail.audit.auditId, run.crawl);
  }
  const saveError = byId('report-save-error');
  byId('save-result').hidden = !retained;
  byId('save-result').onclick = async () => {
    const button = byId('save-result');
    button.disabled = true;
    button.textContent = 'Saving report…';
    saveError.hidden = true;
    try {
      const saved = await api(`${base}/save`, { method: 'POST' });
      location.assign(`/audits/${encodeURIComponent(saved.auditId)}`);
    } catch {
      saveError.textContent = 'Could not save this report. Try again or export a copy before leaving.';
      saveError.hidden = false;
      button.disabled = false;
      button.textContent = 'Save report';
      button.focus({ preventScroll: true });
    }
  };
  const exports = byId('export-links');
  exports.replaceChildren();
  for (const [label, format] of [['Offline HTML', 'html'], ['JSON', 'json'], ['Markdown', 'markdown'], ['AI-readable text', 'llm']]) {
    const link = node('a', label);
    link.href = `${base}/export?format=${format}`;
    exports.append(link);
  }
  renderFindings();
  document.title = 'Audit report — Sonjoo';
  show('report');
  mountExplorer(base, report.extras?.crawlIndex, retained);
  if (!retained) mountComparison('audit-comparison', 'audit-against', 'audit-changes', base, false, auditComparison);
  showReportLocation();
}

function mountScheduleForm(auditId, linkedCrawl) {
  const panel = byId('report-schedule');
  const form = byId('schedule-form');
  const button = form.querySelector('button');
  const select = byId('schedule-interval');
  const feedback = byId('report-schedule-status');
  panel.hidden = false;
  if (!linkedCrawl) {
    byId('report-schedule-hint').textContent = 'Each run follows up to 10 pages on this site. Sonjoo must be running at the scheduled time.';
  }
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (button.getAttribute('aria-disabled') === 'true') return;
    button.setAttribute('aria-disabled', 'true');
    button.setAttribute('aria-busy', 'true');
    select.disabled = true;
    const intervalHours = Number(select.value);
    feedback.textContent = 'Creating schedule…';
    try {
      await api('/api/schedules', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ auditId, intervalHours }),
      });
      feedback.textContent = intervalHours === 24 ? 'The first crawl is scheduled for tomorrow.' : 'The first crawl is scheduled for one week from now.';
      button.textContent = 'Scheduled';
    } catch (failure) {
      feedback.textContent = failure.message;
      button.removeAttribute('aria-disabled');
      select.disabled = false;
    } finally {
      button.removeAttribute('aria-busy');
    }
  });
}

const scheduleRunLabels = {
  running: 'Running',
  completed: 'Completed',
  interrupted: 'Interrupted',
  cancelled: 'Cancelled',
  failed: 'Failed',
};
let scheduleSnapshot;
let scheduleRequest = 0;

async function loadSchedules(quiet = false) {
  const request = ++scheduleRequest;
  const feedback = byId('schedule-history-status');
  const container = byId('schedule-items');
  try {
    const schedules = await api('/api/schedules');
    if (request !== scheduleRequest) return false;
    const snapshot = JSON.stringify(schedules);
    if (snapshot !== scheduleSnapshot) {
      const focused = container.contains(document.activeElement) && document.activeElement.id;
      container.replaceChildren(...schedules.map(renderSchedule));
      if (focused) (byId(focused) ?? byId('crawl-schedules-title')).focus({ preventScroll: true });
      scheduleSnapshot = snapshot;
    }
    if (!quiet || feedback.dataset.loadFailed) {
      feedback.textContent = schedules.length ? '' : 'No scheduled crawls. Open a saved website report to create one.';
      delete feedback.dataset.loadFailed;
    }
    return true;
  } catch (failure) {
    if (!quiet && request === scheduleRequest) {
      feedback.textContent = `Could not load schedules. ${failure.message}`;
      feedback.dataset.loadFailed = 'true';
    }
    return false;
  }
}

function renderSchedule(schedule) {
  const section = node('article', undefined, 'schedule-site');
  const head = node('header');
  const summary = node('div');
  const title = node('h3', schedule.domain);
  const metadata = node('p', schedule.intervalHours === 24 ? 'Daily' : 'Weekly');
  const next = schedule.enabled && dateElement(schedule.nextAt);
  if (next) metadata.append(' · Next run ', next);
  if (!schedule.enabled) metadata.append(' · Paused');
  summary.append(title, metadata);
  const controls = node('div', undefined, 'schedule-controls');
  const period = schedule.intervalHours === 24 ? 'weekly' : 'daily';
  controls.append(
    scheduleAction(schedule, 'frequency', `Switch to ${period}`,
      { intervalHours: schedule.intervalHours === 24 ? 168 : 24 }, `now repeats ${period}`),
    scheduleAction(schedule, 'toggle', schedule.enabled ? 'Pause' : 'Resume',
      { enabled: !schedule.enabled }, schedule.enabled ? 'paused' : 'resumed'),
  );
  head.append(summary, controls);
  section.append(head);
  if (!schedule.runs.length) return section;
  const history = node('ol');
  history.setAttribute('role', 'list');
  history.setAttribute('aria-label', `Recent scheduled runs for ${schedule.domain}`);
  for (const run of schedule.runs) {
    const item = node('li');
    const time = dateElement(run.dueAt);
    if (time) item.append(time);
    const outcome = run.status === 'missed'
      ? `${run.missedCount} missed ${run.missedCount === 1 ? 'run' : 'runs'}`
      : scheduleRunLabels[run.status];
    const detail = node('span');
    detail.append(node('b', outcome));
    if (run.error) detail.append(` · ${run.error}`);
    if (run.regressedRules > 0) {
      detail.append(` · ${run.regressedRules} ${run.regressedRules === 1 ? 'rule regressed' : 'rules regressed'}`);
    }
    if (run.scoreDelta && run.baselineId) {
      const delta = run.scoreDelta < 0 ? `−${Math.abs(run.scoreDelta)}` : `+${run.scoreDelta}`;
      detail.append(` · Score ${delta}`);
    }
    item.append(detail);
    if (run.auditId) {
      const link = node('a', 'View report');
      link.id = `scheduled-report-${run.auditId}`;
      link.href = `/audits/${encodeURIComponent(run.auditId)}`;
      link.setAttribute('aria-label', `View report for ${schedule.domain} · ${time?.textContent ?? ''}`);
      item.append(link);
    }
    history.append(item);
  }
  section.append(history);
  return section;
}

function scheduleAction(schedule, name, label, update, confirmation) {
  const button = node('button', label);
  button.id = `schedule-${name}-${schedule.id}`;
  button.type = 'button';
  button.setAttribute('aria-label', `${label} schedule for ${schedule.domain}`);
  button.addEventListener('click', async () => {
    if (button.getAttribute('aria-disabled') === 'true') return;
    const actions = [...button.parentElement.children];
    for (const action of actions) action.setAttribute('aria-disabled', 'true');
    const feedback = byId('schedule-history-status');
    try {
      await api(`/api/schedules/${schedule.id}`, {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(update),
      });
      if (await loadSchedules()) feedback.textContent = `The schedule for ${schedule.domain} ${confirmation}.`;
    } catch (failure) {
      feedback.textContent = failure.message;
    } finally {
      for (const action of actions) action.removeAttribute('aria-disabled');
    }
  });
  return button;
}

async function loadHistory() {
  const button = byId('more-history');
  button.disabled = true;
  byId('history-loading').hidden = historyOffset > 0;
  try {
    const rows = await api(`/api/audits?limit=${historyPageSize}&offset=${historyOffset}`);
    if (historyOffset === 0 && !rows.length) {
      const empty = node('div', undefined, 'history-empty');
      const start = node('a', 'Run an audit', 'button primary');
      start.href = '/run';
      empty.append(node('p', 'No audits saved yet.'), node('p', 'Save an audit to open it here and follow its score.'), start);
      byId('history-items').append(empty);
    }
    if (rows.length) {
      byId('history-head').hidden = false;
      byId('history-start').hidden = false;
    }
    for (const row of rows) {
      const item = node('a', undefined, 'history-item');
      item.href = `/audits/${encodeURIComponent(row.auditId)}`;
      const info = node('div');
      info.append(node('span', row.startUrl ?? row.domain ?? 'Saved audit', 'history-url'));
      if (row.source === 'schedule') info.append(node('span', 'Scheduled crawl', 'history-source'));
      const date = dateElement(row.startedAt);
      if (date) info.append(date);
      const pages = row.pagesAudited;
      const score = node('span', undefined, 'history-score');
      score.append(node('strong', row.overallScore ?? '—'), node('span', ' / 100'));
      item.append(info, node('span', pages == null ? '—' : `${pages} ${pages === 1 ? 'page' : 'pages'}`, 'history-pages'), score);
      byId('history-items').append(item);
    }
    historyOffset += rows.length;
    button.hidden = rows.length < historyPageSize;
  } finally {
    button.disabled = false;
    byId('history-loading').hidden = true;
  }
}

const pageLimitInput = byId('max-pages');
const decreasePageLimit = byId('decrease-page-limit');
const increasePageLimit = byId('increase-page-limit');

function syncCrawlScope() {
  const list = byId('url-list-mode').checked;
  const crawl = list || byId('crawl').checked;
  byId('website-target').hidden = list;
  byId('list-target').hidden = !list;
  byId('address').disabled = list;
  byId('crawl-choice').hidden = list;
  byId('page-limit').hidden = !crawl || list;
  pageLimitInput.disabled = !crawl || list;
  const value = pageLimitInput.valueAsNumber;
  decreasePageLimit.setAttribute('aria-disabled', String(value <= Number(pageLimitInput.min)));
  increasePageLimit.setAttribute('aria-disabled', String(value >= Number(pageLimitInput.max)));
  for (const [control, field] of [['concurrency-option', 'concurrency'], ['duration-option', 'max-duration']]) {
    byId(control).hidden = !crawl;
    byId(field).disabled = !crawl;
  }
  const singleRender = !crawl && !byId('render-option').hidden && byId('render').checked;
  for (const [control, field] of [['mobile-option', 'mobile'], ['interaction-option', 'interaction']]) {
    byId(control).hidden = !singleRender;
    byId(field).disabled = !singleRender;
  }
  const pageLimit = !crawl ? 1 : pageLimitInput.validity.valid ? value : 0;
  byId('scope-mode').textContent = list ? 'Submitted pages' : crawl ? 'Linked pages' : 'Single page';
  const limit = byId('scope-limit');
  limit.textContent = pageLimit || '—';
  limit.parentElement.hidden = list;
  byId('scope-prefix').hidden = !crawl;
  byId('scope-unit').textContent = pageLimit === 1 ? 'page' : 'pages';
  byId('scope-save').textContent = byId('save').checked ? 'Saved to history.' : 'Temporary unless you save it.';
}

byId('crawl').addEventListener('change', syncCrawlScope);
byId('render').addEventListener('change', syncCrawlScope);
byId('save').addEventListener('change', syncCrawlScope);
for (const mode of ['url-list-mode', 'website-mode']) {
  byId(mode).addEventListener('change', () => {
    auditError();
    syncCrawlScope();
  });
}
byId('url-list').addEventListener('input', () => { byId('url-file').value = ''; });
byId('url-file').addEventListener('change', () => {
  if (byId('url-file').files.length) byId('url-list').value = '';
});
pageLimitInput.addEventListener('input', syncCrawlScope);
for (const [button, step] of [[decreasePageLimit, -1], [increasePageLimit, 1]]) {
  button.addEventListener('click', () => {
    if (button.getAttribute('aria-disabled') === 'true') return;
    pageLimitInput.stepUp(step);
    syncCrawlScope();
  });
}
const auditForm = byId('audit-form');
auditForm.addEventListener('invalid', (event) => {
  const settings = event.target.closest('details');
  if (settings) settings.open = true;
}, true);
for (const type of ['input', 'change']) {
  auditForm.addEventListener(type, (event) => {
    if (event.target.matches('#address, #url-list, #url-file') && auditForm.querySelector('[aria-invalid="true"]')) {
      auditError();
    }
  });
}
auditForm.addEventListener('submit', async (event) => {
  event.preventDefault();
  if (tracking || byId('run-audit').disabled) return;
  auditError();
  const listMode = byId('url-list-mode').checked;
  const address = byId('address');
  const url = listMode ? '' : websiteAddress(address.value.trim());
  if (!listMode && !url) {
    auditError('Enter a website address such as example.com or https://example.com/page.', address);
    return;
  }
  const file = listMode ? byId('url-file').files[0] : null;
  const urlList = byId('url-list');
  if (listMode && !file && !urlList.value.trim()) {
    auditError('Paste at least one URL or choose a CSV file.', urlList);
    return;
  }
  if (file?.size > 2 * 1024 * 1024) {
    auditError('Choose a CSV file no larger than 2 MiB.', byId('url-file'));
    return;
  }
  setBusy(true);
  byId('progress').focus();
  const options = {
    url,
    crawl: byId('crawl').checked,
    measureCwv: byId('render').checked,
    save: byId('save').checked,
    timeout: byId('request-timeout').valueAsNumber || 30000,
  };
  const question = byId('question').value.trim();
  if (question) options.question = question;
  if (options.crawl) options.maxPages = pageLimitInput.valueAsNumber;
  try {
    if (listMode) {
      options.urlList = file ? await file.text() : urlList.value;
      options.listFormat = file ? 'csv' : 'text';
      options.crawl = true;
      delete options.maxPages;
    }
    if (options.crawl) {
      options.concurrency = byId('concurrency').valueAsNumber || 3;
      const duration = byId('max-duration').valueAsNumber;
      if (duration) options.maxDuration = duration;
    } else if (options.measureCwv) {
      options.mobile = byId('mobile').checked;
      options.simulateInteraction = byId('interaction').checked;
    }
    const { runId } = await api('/api/runs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(options),
    });
    await watchRun(runId);
  } catch (failure) {
    setBusy(false);
    const rows = failure.details?.invalidRows ?? [];
    const hint = failure.code === 'run-in-progress'
      ? 'Wait for the current audit to finish or reopen New audit to cancel it.'
      : failure.hint;
    auditError([failure.message, hint, ...rows.slice(0, 5).map((row) => `Row ${row.row} · ${row.value}`)]
      .filter(Boolean).join(' '));
  }
});
byId('stop').addEventListener('click', async () => {
  const button = byId('stop');
  button.disabled = true;
  byId('progress').textContent = 'Cancelling audit…';
  byId('progress').focus();
  try {
    await api('/api/runs/current', { method: 'DELETE' });
  } catch (failure) {
    auditError(failure.message);
    button.disabled = false;
  }
});
byId('status-filter').addEventListener('change', renderFindings);
byId('category-filter').addEventListener('change', renderFindings);
byId('finding-search').addEventListener('input', renderFindings);
byId('more-history').addEventListener('click', () => loadHistory().catch((failure) => error(failure.message)));

async function initialize() {
  const path = location.pathname;
  if (path === '/history') {
    document.title = 'Reports — Sonjoo';
    show('history');
    await Promise.all([loadHistory(), mountScoreHistory(), loadSchedules()]);
    if (location.hash === '#crawl-schedules') byId('crawl-schedules-title').focus();
    setInterval(() => {
      if (!document.hidden) loadSchedules(true);
    }, 15000);
    return;
  }
  const match = path.match(/^\/(audits|runs)\/([a-z0-9-]+)\/?$/);
  if (match) {
    const justCompleted = takeCompletedReport(path);
    const retained = match[1] === 'runs';
    const base = `/api/${match[1]}/${match[2]}`;
    const loading = byId('route-status');
    loading.textContent = 'Opening report…';
    loading.hidden = false;
    try {
      const [detail, info] = await Promise.all([
        api(retained ? `${base}/result` : base),
        api('/api/info').catch(() => null),
      ]);
      categoryNames = new Map((info?.categories ?? []).map(({ id, name }) => [id, name]));
      showReport(detail, base, retained);
      if (justCompleted && detail.result.completionState !== 'completed-with-gaps' && !detail.saveFailed) {
        byId('report-support').hidden = false;
      }
    } catch (failure) {
      document.title = 'Report unavailable — Sonjoo';
      byId('unavailable-message').textContent = failure.status === 404
        ? retained ? 'This temporary report is no longer available. Open a saved report or start a new audit.'
          : 'We couldn’t find this report.'
        : failure.message;
      show('report-unavailable');
    } finally {
      loading.hidden = true;
    }
    return;
  }
  show('start');
  const options = new URLSearchParams(location.search);
  byId('address').value = options.get('url') ?? '';
  byId('question').value = options.get('question') ?? '';
  byId('answer-check').open = Boolean(byId('question').value);
  byId('crawl').checked = options.get('crawl') !== 'false';
  byId('save').checked = options.get('save') !== 'false';
  for (const [key, id] of [['concurrency', 'concurrency'], ['timeout', 'request-timeout'], ['maxDuration', 'max-duration']]) {
    if (options.has(key)) byId(id).value = options.get(key);
  }
  byId('mobile').checked = options.get('mobile') === 'true';
  byId('interaction').checked = options.get('simulateInteraction') === 'true';
  const source = options.get('fromList');
  if (source && /^\/api\/(audits|runs)\/[0-9-]+-[a-z0-9]+$/.test(source)) {
    try {
      const { scope } = await api(source + '/crawl?limit=1');
      byId('url-list').value = scope.seeds.join('\n');
      byId('url-list-mode').checked = true;
    } catch (failure) {
      error(failure.message);
    }
  }
  const maxPages = Number(options.get('maxPages'));
  if (Number.isInteger(maxPages) && maxPages >= 1 && maxPages <= 1000) {
    pageLimitInput.value = maxPages;
  }
  syncCrawlScope();
  api('/api/audits?limit=1').then(([latest]) => {
    if (!latest?.auditId) return;
    const link = byId('latest-report');
    link.href = `/audits/${encodeURIComponent(latest.auditId)}`;
    link.hidden = false;
  }).catch(() => {});
  const info = await api('/api/info');
  const canRender = info.capabilities?.browserRender === true;
  byId('render-option').hidden = !canRender;
  byId('render').checked = canRender && options.get('render') === 'true';
  syncCrawlScope();
  const current = await api('/api/runs/current');
  if (current.run?.runId) {
    try {
      await watchRun(current.run.runId);
    } catch (failure) {
      auditError(failure.message);
    }
  }
}
window.addEventListener('pageshow', (event) => {
  if (event.persisted) byId('report-support').hidden = true;
});
initialize().catch((failure) => error(failure.message));
