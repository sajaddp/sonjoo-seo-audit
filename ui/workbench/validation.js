import { api, el, reportHref, table, urlDetailHref } from './core.js';

const outcomes = [
  ['resolved', 'resolved', 'Resolved', 'ok'],
  ['persistent', 'persistent', 'Persistent', 'warning'],
  ['improved', 'improved', 'Improved', 'ok'],
  ['regressed', 'regressed', 'Regressed', 'danger'],
  ['newly-detected', 'newlyDetected', 'Newly detected', 'danger'],
  ['inconclusive', 'inconclusive', 'Inconclusive', 'warning'],
];
const ruleStates = { pass: 'Passed', warn: 'Warning', fail: 'Failed', 'not-measured': 'Not measured' };
const pageSize = 25;
const number = new Intl.NumberFormat();
const button = (label, action, attrs = {}) => el('button', { type: 'button', class: 'button', onclick: action, ...attrs }, label);
const link = (href, label, attrs = {}) => el('a', { href, ...attrs }, label);

function outcomePill(status) {
  const [, , label, tone] = outcomes.find(([id]) => id === status) ?? outcomes.at(-1);
  return el('span', { class: `pill ${tone}` }, label);
}

function planScope(plan) {
  if (plan.scope === 'site-crawl') return 'Website crawl';
  return plan.urlCount === 1 ? '1 selected URL' : `${number.format(plan.urlCount ?? 0)} selected URLs`;
}

export function fixValidationAction(context, selection, label = 'Validate fix', name = label) {
  if (context.result.extras?.fixValidation) return null;
  const status = el('p', { class: 'validation-feedback', role: 'status' });
  const error = el('p', { class: 'validation-error', role: 'alert' });
  const body = el('div', { class: 'validation-action-body' });
  const trigger = el('summary', { 'aria-label': name }, label);
  const disclosure = el('details', { class: 'report-disclosure validation-action' }, trigger, body);
  if (context.retained) {
    body.append(el('p', {}, 'Save this report to keep the original evidence for validation.'),
      button('Go to Save report', () => {
        const save = document.getElementById('save-audit-report');
        save?.focus();
      }));
    return disclosure;
  }

  const endpoint = `${context.base}/validation`;
  const start = button('Start validation', startValidation, { class: 'button primary' });
  const retry = button('Retry loading scope', () => loadPlan(true));
  let loading = false;
  let loaded = false;
  let starting = false;

  async function loadPlan(focusStart = false) {
    if (loading || loaded) return;
    loading = true;
    error.textContent = '';
    status.textContent = 'Checking the original audit…';
    retry.hidden = true;
    try {
      const plan = await api(`${endpoint}?${new URLSearchParams(selection)}`);
      if (!disclosure.isConnected) return;
      loaded = true;
      const preview = el('div', { class: 'validation-preview' },
        el('p', {}, el('strong', {}, planScope(plan))),
        plan.reason && el('p', {}, plan.reason),
        plan.scope === 'site-crawl' && Number.isFinite(plan.pageLimit)
          && el('p', { class: 'muted' }, `Page limit: ${number.format(plan.pageLimit)}`),
        plan.coverageNote && el('p', { class: 'validation-coverage' }, plan.coverageNote));
      const urls = Array.isArray(plan.urls) ? plan.urls.slice(0, 5) : [];
      if (urls.length) {
        preview.append(el('details', {}, el('summary', {}, plan.scope === 'site-crawl'
          ? 'Affected URLs in the original audit' : 'URLs in scope'),
          el('ul', {}, urls.map((url) => el('li', {}, url))),
          plan.urlCount > urls.length && el('p', {}, `${number.format(plan.urlCount - urls.length)} more URLs`)));
      }
      status.textContent = '';
      body.prepend(preview, start);
      if (focusStart && disclosure.open) start.focus();
    } catch (failure) {
      error.textContent = failure.message || 'The validation scope could not be loaded.';
      retry.hidden = failure.status != null && failure.status < 500 && failure.status !== 429;
      if (disclosure.open && document.activeElement === document.body) (retry.hidden ? trigger : retry).focus();
    } finally {
      loading = false;
      status.textContent = '';
    }
  }

  async function startValidation() {
    if (starting) return;
    starting = true;
    start.setAttribute('aria-disabled', 'true');
    status.textContent = 'Starting validation…';
    error.textContent = '';
    try {
      const { runId } = await api(endpoint, { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(selection) });
      location.assign(`/activity?${new URLSearchParams({ run: runId, open: 'report' })}`);
    } catch (failure) {
      starting = false;
      start.removeAttribute('aria-disabled');
      status.textContent = '';
      error.textContent = failure.message || 'Validation could not be started.';
      if (failure.status === 409) error.append(' ', link('/activity', 'Open Activity'));
    }
  }

  retry.hidden = true;
  body.append(status, error, retry);
  disclosure.addEventListener('toggle', () => { if (disclosure.open) loadPlan(); });
  return disclosure;
}

function observation(row) {
  if (!row) return el('span', { class: 'muted' }, 'Evidence unavailable');
  return el('div', { class: 'validation-observation' },
    el('strong', {}, ruleStates[row.status] ?? 'Evidence unavailable'),
    row.message && el('p', {}, row.message));
}

export function renderFixValidation(host, context) {
  const { baselineAuditId, plan, outcome } = context.result.extras.fixValidation;
  const { counts = {}, items = [], status, coverage } = outcome;
  const baseline = reportHref(baselineAuditId);
  const heading = el('h2', { tabindex: '-1' }, 'Fix validation');
  const stats = el('dl', { class: 'validation-counts' }, outcomes.map(([, key, label]) =>
    el('div', {}, el('dt', {}, label), el('dd', {}, Number.isFinite(counts[key]) ? number.format(counts[key]) : '—'))));
  host.append(el('header', { class: 'report-section-heading' }, heading,
    el('p', {}, 'Compared with the original audit. Only the selected checks are included.')), el('div', { class: 'row validation-links' },
    outcomePill(status), link(baseline, 'Open original audit')),
    el('p', { class: 'muted validation-scope' }, planScope(plan)), stats);

  if (coverage?.reason) host.append(el('p', { class: 'validation-coverage' }, coverage.reason));
  if (!items.length) {
    host.append(el('p', { class: 'muted' }, 'No comparable issue evidence is available.'));
    return;
  }

  const resultsHeading = el('h3', { id: 'validation-evidence-title', tabindex: '-1' }, 'Validation evidence');
  const grid = el('div', { class: 'validation-table' });
  const paginationStatus = el('p', { class: 'validation-feedback', role: 'status' });
  const previous = button('Previous', () => change(-1));
  const next = button('Next', () => change(1));
  const pagination = el('nav', { class: 'row validation-pagination', 'aria-label': 'Validation evidence pages' }, previous, paginationStatus, next);
  let offset = 0;

  function change(direction) {
    offset += direction * pageSize;
    redraw();
    if ((direction > 0 ? next : previous).disabled) resultsHeading.focus();
  }

  function redraw() {
    const shown = items.slice(offset, offset + pageSize);
    grid.replaceChildren(table(['Check and URL', 'Result', 'Original audit', 'Validation audit'], shown.map((item) => {
      const { url, ruleId, ruleName } = item;
      const evidenceHref = (hasInventory, result) => hasInventory && url && ['fail', 'warn'].includes(result?.status)
        ? urlDetailHref(url, 'validation-' + context.id, ruleId) : '#finding-' + encodeURIComponent(ruleId);
      const original = baseline + evidenceHref(plan.baselineHasInventory, item.before);
      const current = evidenceHref(context.result.extras.crawlIndex?.available, item.after);
      return [el('div', { class: 'validation-observation' }, el('strong', {}, ruleName || ruleId),
        url && el('p', { class: 'investigation-address' }, url)),
      el('div', { class: 'validation-observation' }, outcomePill(item.status), item.reason && el('p', {}, item.reason)),
      el('div', { class: 'validation-observation' }, el('strong', { class: 'validation-mobile-label' }, 'Original audit'),
        observation(item.before), item.before && link(original, 'Open original evidence',
        { 'aria-label': `Open original evidence for ${ruleName || ruleId} on ${url}` })),
      el('div', { class: 'validation-observation' }, el('strong', { class: 'validation-mobile-label' }, 'Validation audit'),
        observation(item.after), item.after && link(current, 'Open validation evidence',
        { 'aria-label': `Open validation evidence for ${ruleName || ruleId} on ${url}` }))];
    }), { label: 'Before and after evidence' }));
    paginationStatus.textContent = `Showing ${number.format(offset + 1)}–${number.format(offset + shown.length)} of ${number.format(items.length)}`;
    previous.disabled = offset <= 0;
    next.disabled = offset + pageSize >= items.length;
  }

  redraw();
  host.append(el('section', { class: 'validation-evidence', 'aria-labelledby': resultsHeading.id },
    resultsHeading,
    outcome.truncated && el('p', { class: 'muted' }, `Showing evidence for ${number.format(items.length)} of ${number.format(outcome.total)} recorded outcomes.`),
    grid, items.length > pageSize && pagination));
}
