import Exports from '../studio/src/report/Exports.svelte';
import { mount } from 'svelte';
import Overview from '../studio/src/report/Overview.svelte';
import Priorities from '../studio/src/report/Priorities.svelte';
import Ask from '../studio/src/report/Ask.svelte';
import { crawlReviewResults } from './prompts.js';
import { isolateLtr, language, translated, t } from './locale.js';
import { repairMatrix, citations, narrativeEditor } from './planning.js';
import { sheetDialog } from './sheets.js';
import { repairExposure } from './search-insights.js';
import { renderSearchConsole } from './search-console.js';
import { looker, rankHistory } from './enrichment.js';
import { historyPanel } from './history-metrics.js';
import { api, affectedReach, classificationLabels, counted, destinationCounts, statusClasses, indexabilityNames, sharedDestination, sharedTarget, collectionDetails, conservativeScoreBounds, el, emptyState, formatDate, getInfo, icon, issueAction, issueAdvice, pageHeader, provisionalScore, repairName, reportHref, safeAddress, scoreHeadlineWithheld, scoringModelLabel, siteArchitectureHref, urlDetailHref, urlDetailRoute } from './core.js';
import { fixValidationAction, renderFixValidation } from './validation.js';
import { extractionEvidence } from './extraction-results.js';

const statusLabels = {
  fail: 'Failed',
  warn: 'Warning',
  pass: 'Passed',
  'not-measured': 'Not measured',
  'not-applicable': 'Not applicable',
  'unknown-applicability': 'Unknown applicability',
  advisory: 'Advisory',
};
const reasons = {
  'needs-browser': t('Browser rendering required'),
  'needs-render': t('Browser rendering required'),
  'probe-failed': t('Measurement failed'),
  'resources-blocked': t('The rendering profile blocked requests needed for verification.'),
  'render-unverified': t('The rendered page did not provide enough evidence to verify this check.'),
  'needs-crawl': t('Crawl required'),
  'manual-review': t('Manual review required'),
  'could-not-verify': t('Could not verify'),
  'not-applicable': t('Does not apply to the page'),
  'not-compared': t('No comparison available'),
  unsupported: t('Unsupported by this audit'),
  unspecified: t('Reason unavailable'),
};
const pageSize = 16;

const link = (href, text, className) => el('a', { href, ...(className ? { class: className } : {}) }, text);
const button = (text, action, className = 'button') =>
  el('button', { type: 'button', class: className, onClick: action }, text);
const ruleStatus = (row) => {
  if (row.scoringRole === 'unmeasured') return 'not-measured';
  if (['not-applicable', 'unknown-applicability'].includes(row.scoringRole)) return row.scoringRole;
  if (row.status === 'not-measured') {
    if (['not-applicable', 'needs-crawl', 'needs-render'].includes(row.reason)) return 'not-applicable';
    if (row.reason === 'unknown-applicability') return row.reason;
  }
  return row.advisory && row.status !== 'not-measured' ? 'advisory' : row.status;
};
function findingMessage(row) {
  if (row.status === 'pass' && row.scoringRole === 'unmeasured') {
    if (row.reason === 'resources-blocked' || row.reason === 'render-unverified') return null;
    if (row.details?.renderedEvidence === 'unmeasured') return reasons['render-unverified'];
  }
  return t(row.message);
}
const scoringRoleLabels = {
  measured: t('Scored'),
  mixed: t('Scored and diagnostic evidence'),
  diagnostic: t('Diagnostic only'),
  'not-applicable': t('Outside scoring scope'),
  unmeasured: t('Missing score evidence'),
  'unknown-applicability': t('Unknown scoring applicability'),
};
const findingHash = (id) => '#finding-' + encodeURIComponent(id);
const fixHash = (id) => '#fix-' + encodeURIComponent(id);
const architectureIssues = {
  'links-broken-internal': 'broken',
  'crawl-sitemap-orphan-urls': 'orphan',
  'links-depth': 'deep',
};
const priorityTitle = fixes => fixes.some(needsReview) ? t('Prioritized issues') : t('Prioritized fixes');
const needsReview = fix => fix?.reviewState === 'needs-verification';
const defaultClass = { fail: 'issue', warn: 'warning' };
const priorityLabels = { high: t('Higher priority'), low: t('Lower priority') };
const countFormat = new Intl.NumberFormat(language);
function severityBreakdown(row, fix, formatCount = counted) {
  if (fix?.targetScope === 'site' || row.targetScope === 'site') return null;
  const counts = Number.isInteger(fix?.failedPages) ? fix : row;
  const { failedPages, warningPages } = counts;
  if (!Number.isInteger(failedPages) || failedPages < 1) return null;
  if (Number.isInteger(warningPages) && warningPages > 0) {
    return `${formatCount(failedPages, 'failure')} · ${formatCount(warningPages, 'warning')}`;
  }
  const affected = counts.affectedPages ?? counts.affectedUrls;
  return affected > failedPages
    ? `${formatCount(failedPages, 'failure')} · ${formatCount(affected - failedPages, 'additional affected page')}` : null;
}

function statusChip(status) {
  return el('span', { class: 'report-chip', 'data-tone': status }, t(statusLabels[status]) ?? status ?? '—');
}

function address(value) {
  const url = safeAddress(value);
  return url ? el('a', { href: url, dir: 'ltr', rel: 'noopener noreferrer', target: '_blank' }, value)
    : el('span', {}, value || '—');
}

function descriptionList(values, className) {
  const list = el('dl', { class: className });
  for (const [label, value] of values) {
    if (value == null || value === '') continue;
    list.append(el('div', {}, el('dt', {}, label), el('dd', {}, value)));
  }
  return list;
}

function sectionHeading(title, caption) {
  const wrapper = el('header', { class: 'report-section-heading' }, el('h2', { tabindex: '-1' }, title));
  if (caption) wrapper.append(el('p', {}, caption));
  return wrapper;
}

function disclosure(title, ...content) {
  return el('details', { class: 'report-disclosure' }, el('summary', {}, title), ...content);
}

function showError(container, message) {
  container.append(el('p', { class: 'report-feedback', role: 'alert' }, message));
}

function consumeCompletion() {
  try {
    const key = 'sonjoo-completed-report';
    if (sessionStorage.getItem(key) !== location.pathname) return false;
    sessionStorage.removeItem(key);
    return true;
  } catch {
    return false;
  }
}

function rerunLink({ base, result, audit, retained }) {
  const run = { ...audit?.run, ...result.run };
  const query = new URLSearchParams({ url: result.url ?? audit?.startUrl ?? '', save: String(run.save ?? !retained) });
  if (!retained && audit?.auditId && audit.run?.effectiveOptions) query.set('fromAudit', audit.auditId);
  for (const key of ['crawl', 'discoverSitemaps', 'maxPages', 'maxDepth', 'concurrency', 'timeout', 'maxDuration', 'mobile', 'mobileBudget', 'simulateInteraction', 'question']) {
    if (run[key] != null) query.set(key, run[key]);
  }
  if (run.discoverJavascript === true || typeof run.measureCwv === 'boolean') {
    query.set('render', run.discoverJavascript === true || run.measureCwv);
  }
  if (run.sitemapOnly) query.set('mode', 'sitemap');
  if (result.extras?.crawlIndex?.scope?.mode === 'list') query.set('fromList', base);
  return link('/run?' + query, t('Audit again'), 'button');
}

function brandingDialog(context, restoreFocus) {
  const narrative = narrativeEditor(() => context.citations());
  const agency = el('input', { id: 'pdf-agency', type: 'text', maxlength: 100 });
  const client = el('input', { id: 'pdf-client', type: 'text', maxlength: 100 });
  const logo = el('input', { id: 'pdf-logo', type: 'file', accept: 'image/png,.png', 'aria-describedby': 'pdf-logo-hint' });
  const feedback = el('p', { class: 'report-feedback', role: 'status' });
  const download = el('button', { type: 'submit', class: 'button primary' });
  const heading = el('h2', { id: 'report-branding-title' });
  const legend = el('legend');
  let format;
  const close = button(t('Cancel'), () => dialog.close());
  const whiteLabel = el('input', { type: 'checkbox' });
  const sections = [['findings', t('Prioritized findings')], ['categories', t('Category scores and coverage')],
    ['advisory', 'E-E-A-T and GEO evidence']].map(([value, name]) =>
    el('label', {}, el('input', { type: 'checkbox', name: 'sections', value, checked: true }), name));
  const preview = el('button', { type: 'submit' }, t('Preview PDF'));
  const openPreview = el('a', { target: '_blank', rel: 'noopener', hidden: true }, t('Open PDF preview'));
  function clearPreview() {
    if (openPreview.href) URL.revokeObjectURL(openPreview.href);
    openPreview.removeAttribute('href');
    openPreview.hidden = true;
    feedback.textContent = '';
  }
  const field = (label, input) => el('div', { class: 'field' }, el('label', { for: input.id }, label), input);
  const form = el('form', { class: 'report-branding-form' },
    field(t('Agency name'), agency), field(t('Client name'), client), field(t('Agency logo'), logo),
    el('p', { id: 'pdf-logo-hint', class: 'muted' }, t('PNG, up to 256 KB. Branding applies to this download.')),
    el('label', { class: 'pdf-choice' }, whiteLabel, t('White label · Remove Sonjoo branding')),
    el('fieldset', { class: 'pdf-sections' }, legend, sections,
      [['coverage', t('Rule coverage')], ['outcomes', t('Check outcomes')]].map(([key, title]) =>
        el('div', { class: 'pdf-distribution' }, el('span', {}, title),
          ['Chart', 'Table'].map(part => el('label', {}, el('input', {
            type: 'checkbox', name: 'sections', value: key + part, 'aria-label': title + ' ' + t(part),
          }), t(part))))),
      el('p', { class: 'muted' }, t('Summary, scope and score limits are always included. Sections without data are omitted.'))),
    narrative.element, feedback, openPreview, el('div', { class: 'row' }, download, preview, close));
  const dialog = el('dialog', { class: 'panel report-branding', 'aria-labelledby': 'report-branding-title' },
    heading, form);
  form.addEventListener('input', clearPreview);
  dialog.addEventListener('close', () => { clearPreview(); restoreFocus.focus(); });
  dialog.addEventListener('cancel', (event) => { if (download.disabled) event.preventDefault(); });
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    const selected = new FormData(form).getAll('sections');
    if (!selected.length) {
      feedback.textContent = 'Choose at least one report section.';
      sections[0].querySelector('input').focus();
      return;
    }
    if (!narrative.check()) {
      narrative.element.open = true;
      narrative.draft.focus();
      return;
    }
    const file = logo.files[0];
    if (file?.size > 256 * 1024) {
      feedback.textContent = 'Choose a PNG logo no larger than 256 KB.';
      logo.focus();
      return;
    }
    download.disabled = preview.disabled = close.disabled = true;
    const body = { agency: agency.value, client: client.value, whiteLabel: whiteLabel.checked, sections: selected };
    if (narrative.draft.value.trim()) body.narrative = narrative.draft.value;
    for (const input of form.querySelectorAll('input, textarea, select')) input.disabled = true;
    const html = format === 'client-html';
    const failure = html ? t('Could not generate the HTML. Try again.') : t('Could not generate the PDF. Try again.');
    feedback.textContent = html ? t('Preparing HTML…') : t('Preparing PDF…');
    try {
      if (file) {
        const bytes = new Uint8Array(await file.arrayBuffer());
        let binary = '';
        for (const byte of bytes) binary += String.fromCharCode(byte);
        body.logo = btoa(binary);
      }
      const response = await fetch(`${context.base}/export?format=${format}`, {
        method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
      });
      if (!response.ok) {
        const error = await response.json().catch(() => null);
        throw new Error(error?.error?.message ?? failure);
      }
      const url = URL.createObjectURL(await response.blob());
      if (event.submitter === preview) {
        clearPreview();
        openPreview.href = url;
        openPreview.hidden = false;
        feedback.textContent = t('Preview ready. Opens in a new tab.');
        return;
      }
      const filename = response.headers.get('Content-Disposition')?.match(/filename="([a-z0-9.-]+)"/i)?.[1];
      const attachment = el('a', { href: url, download: filename ?? (html ? 'seo-report-client.html' : 'seo-report.pdf') });
      form.append(attachment);
      attachment.click();
      attachment.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      form.reset();
      feedback.textContent = '';
      dialog.close();
    } catch (error) {
      feedback.textContent = error.message || failure;
    } finally {
      for (const input of form.querySelectorAll('input, textarea, select')) input.disabled = false;
      download.disabled = preview.disabled = close.disabled = false;
      if (!openPreview.hidden && event.submitter === preview) openPreview.focus();
    }
  });
  function open(type) {
    format = type;
    const html = type === 'client-html';
    heading.textContent = html ? t('Brand the HTML report') : t('Brand the PDF report');
    legend.textContent = html ? t('Include in the HTML') : t('Include in the PDF');
    download.textContent = html ? t('Download HTML') : t('Download PDF');
    preview.hidden = html;
    narrative.refresh();
    dialog.showModal();
  }
  return { dialog, open };
}

function reportMenu(toggle) {
  const menu = el('details', { class: 'report-downloads' }, toggle);
  menu.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape' || !menu.open) return;
    event.preventDefault();
    menu.open = false;
    toggle.focus();
  });
  menu.addEventListener('focusout', (event) => {
    if (!menu.contains(event.relatedTarget)) menu.open = false;
  });
  menu.addEventListener('click', (event) => {
    if (event.target.closest('a')) {
      menu.open = false;
      toggle.focus();
    }
  });
  return menu;
}

// Transfer only filters, never page offsets, selected URLs or audit IDs from the old result.
function switchedFilters(section) {
  const state = history.state;
  if (!state) return null;
  if (['fix-queue', 'report-findings'].includes(section) && state.investigation) {
    const { search, category, status, classification } = state.investigation;
    return { investigation: { search, category, status, classification } };
  }
  if (section === 'crawl-explorer' && state.selection != null) {
    return { selection: state.selection, limit: state.limit, social: state.social };
  }
  if (section === 'search-console' && state.searchConsole) return { searchConsole: { ...state.searchConsole, offset: 0 } };
  if (section === 'site-architecture' && state.architecture) {
    return { architecture: { ...state.architecture, selectedUrl: null, focusedUrl: null, offset: 0 } };
  }
  return null;
}

const switchKey = 'sonjoo-switch-audit';

function restoreSwitchedFilters(site) {
  try {
    const next = JSON.parse(sessionStorage.getItem(switchKey));
    sessionStorage.removeItem(switchKey);
    if (site && next?.site === site && next.href === location.href && !history.state) history.replaceState(next.filters, '');
  } catch { /* Private browsing can disable tab storage. */ }
}

function auditPicker({ id }, site, date) {
  const toggle = el('summary', { 'aria-label': t('Switch audit, {date}', { date: formatDate(date) }) },
    icon('schedule', 16), el('time', { datetime: date }, formatDate(date)));
  const picker = reportMenu(toggle);
  picker.classList.add('report-picker');
  const historyUrl = '/history?' + new URLSearchParams({ domain: site });
  const list = el('ul', { class: 'report-download-menu', 'aria-label': t('Recent audits for {site}', { site: isolateLtr(site) }) });
  picker.append(list);
  picker.addEventListener('toggle', async () => {
    if (!picker.open) return;
    const status = el('li', { role: 'status' }, t('Looking up recent audits…'));
    const history = el('li', {}, link(historyUrl, t('All reports for {site}', { site: isolateLtr(site) })));
    list.replaceChildren(status, history);
    try {
      const recent = await api('/api/audits?' + new URLSearchParams({ domain: site, limit: 8 }));
      if (status.parentNode !== list) return;
      const rows = recent.filter(row => row.auditId !== id);
      if (!rows.length) {
        status.textContent = t('No other reports for this site.');
        return;
      }
      const section = reportSection(decodeHash())[0];
      status.replaceWith(...rows.map(row => {
        const sectionHash = row.source === 'validation' ? '#fix-validation'
          : section && !['report', 'fix-validation'].includes(section) ? '#' + section : '';
        const label = row.source === 'validation' ? t('Fix validation') : counted(row.pagesAudited, 'page');
        const anchor = link(reportHref(row.auditId) + sectionHash, [
          el('strong', {}, formatDate(row.completedAt ?? row.startedAt)), el('span', {}, label),
          el('bdi', {}, row.startUrl || row.domain), el('code', {}, row.auditId),
        ]);
        anchor.onclick = event => {
          if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || row.source === 'validation') return;
          const filters = switchedFilters(section);
          try {
            if (filters) sessionStorage.setItem(switchKey, JSON.stringify({ site, href: anchor.href, filters }));
          } catch { /* The link still works when tab storage is disabled. */ }
        };
        return el('li', {}, anchor);
      }));
    } catch (error) {
      status.textContent = t('Could not load recent audits. ') + error.message;
    }
  });
  return picker;
}

function reportTools(context, site) {
  const actions = el('div', { class: 'row report-tools' }, rerunLink(context));
  const toggle = el('summary', { class: 'button' }, icon('download', 16), t('Export report'));
  const exports = reportMenu(toggle);
  const formats = el('ul', { class: 'report-download-menu' });
  const branding = brandingDialog(context, toggle);
  actions.append(branding.dialog);
  function sheets() {
    exports.open = false;
    toggle.focus();
    sheetDialog({
      label: ('Audit · ' + (site || context.id)).slice(0, 110),
      description: 'Create a new spreadsheet from this audit. Existing files stay unchanged.',
      prepare: (title, _, signal) => api(context.base + '/export?format=sheets', {
        signal, method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ title }),
      }),
    });
  }
  mount(Exports, { target: formats, props: {
    base: context.base, pdf: context.pdfAvailable, sheets,
    brand: format => { exports.open = false; branding.open(format); },
  } });
  exports.append(formats);
  document.addEventListener('click', (event) => {
    for (const menu of document.querySelectorAll('.report-downloads[open]')) {
      if (!menu.contains(event.target)) menu.open = false;
    }
  });
  actions.append(exports);
  if (context.retained) {
    const feedback = el('p', { class: 'report-feedback', role: 'alert' });
    feedback.hidden = true;
    const save = button(t('Save report'), async () => {
      save.disabled = true;
      save.textContent = t('Saving report…');
      feedback.hidden = true;
      try {
        const saved = await api(context.base + '/save', { method: 'POST' });
        location.assign(reportHref(saved.auditId) + location.hash);
      } catch {
        feedback.textContent = 'Could not save this report. Retry or export a copy before opening another audit.';
        feedback.hidden = false;
        save.disabled = false;
        save.textContent = t('Save report');
        save.focus();
      }
    }, 'button primary');
    save.id = 'save-audit-report';
    actions.prepend(save);
    actions.append(feedback);
  }
  return actions;
}

function scheduleControl(context) {
  const cadence = el('select', { name: 'intervalHours', id: 'report-schedule-interval' },
    el('option', { value: '24' }, t('Daily')), el('option', { value: '168' }, t('Weekly')));
  const status = el('p', { role: 'status', class: 'report-inline-status' });
  const create = button('Create schedule', async () => {
    const intervalHours = Number(cadence.value);
    create.disabled = true;
    cadence.disabled = true;
    status.textContent = 'Creating schedule…';
    try {
      await api('/api/schedules', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ auditId: context.id, intervalHours }) });
      create.textContent = 'Scheduled';
      status.textContent = intervalHours === 24 ? 'The first crawl is scheduled for tomorrow.'
        : 'The first crawl is scheduled for one week from now.';
    } catch (error) {
      status.textContent = error.message;
      create.disabled = false;
      cadence.disabled = false;
      create.focus();
    }
  }, 'button primary');
  const schedule = disclosure(t('Schedule this crawl'),
    el('p', {}, 'The schedule follows an available linked-page default or starts with settings from this audit. Keep Sonjoo open at the scheduled time.'),
    el('div', { class: 'report-schedule-controls' },
      el('label', { class: 'field', for: 'report-schedule-interval' }, el('span', {}, 'Repeat'), cadence),
      create, link('/schedules', t('Manage schedules'))), status, looker(context.id));
  schedule.id = 'report-schedule';
  return schedule;
}

function coverageBlock(context) {
  const { result } = context;
  const coverage = result.ruleCoverage;
  if (!coverage) return null;
  const entries = [
    [t('Scored'), coverage.measuredResults, 'measured'],
    [t('Advisory'), coverage.advisoryResults, 'advisory'],
    [t('Diagnostic'), coverage.diagnosticResults, 'advisory'],
    [t('Not measured'), coverage.notMeasuredResults, 'unmeasured'],
    [t('Not applicable'), coverage.notApplicableResults, 'unmeasured'],
    [t('Unknown applicability'), coverage.unknownApplicabilityResults, 'unmeasured'],
  ].filter(([, count]) => Number.isFinite(count));
  const total = entries.reduce((sum, [, count]) => sum + count, 0);
  const description = el('dl', { class: 'report-coverage-legend' });
  for (const [label, value, tone] of entries) {
    const bar = el('span', { 'data-tone': tone });
    bar.style.width = (total ? 100 * value / total : 0) + '%';
    description.append(el('div', {}, el('dt', {}, label), el('dd', {},
      el('span', { class: 'bucket-track', 'aria-hidden': 'true' }, bar), el('strong', {}, value.toLocaleString()))));
  }
  const metadata = descriptionList([['Rules in catalog', coverage.catalogSize], ['Rules selected', coverage.selectedRules]],
    'report-small-facts');
  const explanation = el('div', {},
    el('p', { class: 'muted' }, 'Totals count individual rule results from each checked page.'), metadata);
  if (coverage.inferred) explanation.append(el('p', { class: 'muted' }, 'Rule selection is inferred from saved results.'));
  const reasonList = el('ul', { class: 'report-line-list' });
  for (const [id, count] of Object.entries(coverage.unmeasuredReasons ?? {})) {
    reasonList.append(el('li', {}, el('span', {}, reasons[id] ?? id.replaceAll('-', ' ')), el('strong', {}, count)));
  }
  if (reasonList.childElementCount) explanation.append(reasonList);
  return el('section', { class: 'report-summary-block' }, el('h3', {}, t('Rule coverage')),
    el('p', { class: 'muted' }, counted(total, 'page result')), description, disclosure(t('Coverage details'), explanation));
}

function recordedOutcomeCount(result, role, status) {
  const categories = (result.categoryResults ?? []).filter((category) => category.outcomes);
  if (!categories.length) return null;
  return categories.reduce((total, category) => total + (category.outcomes[role]?.[status] ?? 0), 0);
}

function capBlock({ result }) {
  const cap = result.scoreCap ?? result.extras?.scoreCap;
  const waived = result.waivedCaps ?? result.extras?.waivedCaps;
  if (!cap?.caps?.length && !waived?.length) return null;
  const block = el('section', { class: 'report-summary-block report-score-note' }, el('h3', {}, 'Foundational score limits'));
  if (cap?.caps?.length) {
    const list = el('ul', {});
    for (const entry of cap.caps) {
      const ceiling = Number.isFinite(entry.ceiling) ? `Ceiling of ${entry.ceiling}/100` : 'Eligibility blocker';
      list.append(el('li', {}, el('strong', {}, ceiling), entry.reason ? ' · ' + entry.reason : ''));
    }
    block.append(list);
  }
  if (waived?.length) {
    const list = el('ul', {});
    for (const entry of waived) {
      const label = typeof entry === 'string' ? entry : entry.reason ?? entry.id;
      if (label) list.append(el('li', {}, label));
    }
    if (list.childElementCount) block.append(disclosure('Waived penalties', list));
  }
  return block;
}

function answerBlock(aeo) {
  if (!aeo?.state) return null;
  const status = ({ 'answer-found': 'Answer passage found', inconclusive: 'Inconclusive', unavailable: t('Unavailable') })[aeo.state];
  const section = el('section', { class: 'report-summary-block report-answer' }, el('h3', {}, 'Local answer check (AEO)'),
    descriptionList([[t('Question'), aeo.question], [t('Result'), status],
      [t('Page'), aeo.evidenceUrl || aeo.pageUrl ? address(aeo.evidenceUrl || aeo.pageUrl) : null]], 'report-small-facts'));
  if (aeo.passage) section.append(el('blockquote', {}, aeo.passage));
  if (aeo.reason) section.append(el('p', {}, aeo.reason));
  if (aeo.missing?.length) section.append(el('p', { class: 'muted' }, 'Missing terms · ' + aeo.missing.join(', ')));
  if (aeo.sources?.length) {
    const list = el('ul', {});
    for (const source of aeo.sources) list.append(el('li', {}, source.label ? source.label + ' · ' : '', address(source.url)));
    section.append(el('h4', {}, 'Sources in the passage'), list);
  }
  if (aeo.method) section.append(el('p', { class: 'muted' }, aeo.method));
  return section;
}

function offerSupport(pages, priorities) {
  const key = 'sonjoo-donation-prompt';
  const cooldown = 30 * 24 * 60 * 60 * 1000;
  try {
    const next = localStorage.getItem(key);
    if (next === 'never' || Number(next) > Date.now()) return;
    localStorage.setItem(key, String(Date.now() + cooldown));
  } catch {
    return;
  }

  function dismiss() {
    prompt.remove();
    priorities.querySelector('h3').focus();
  }

  function optOut() {
    try {
      localStorage.setItem(key, 'never');
    } catch {
      if (!prompt.querySelector('[role="alert"]')) {
        showError(prompt, 'Could not save this preference. Choose “Maybe later” to dismiss this message.');
      }
      return;
    }
    dismiss();
  }

  const prompt = el('aside', { class: 'report-support', 'aria-labelledby': 'support-title' },
    el('div', {},
      el('h2', { id: 'support-title' }, `You just audited ${counted(pages, 'page')} for free!`),
      el('p', {}, 'Professional SEO crawlers can cost over $200 a year. Help keep Sonjoo free and open source.'),
      el('p', {}, 'Join other supporters and ', el('strong', {}, 'donate $1 today'), ' from your wallet.')),
    el('div', { class: 'support-actions' },
      link('/donate', [icon('heart', 18), t('Donate to Sonjoo')], 'button primary'),
      el('div', {}, button('Maybe later', dismiss), button('Don’t show again', optOut))));
  priorities.after(prompt);
}

function inventoryBreakdown(coverage, key, title, labels) {
  const values = coverage?.[key];
  if (!values || Object.entries(values).some(([id, count]) =>
    !Object.hasOwn(labels, id) || !Number.isSafeInteger(count) || count < 0)) return null;
  const buckets = Object.entries(labels).filter(([id]) => values[id] > 0);
  if (!buckets.length) return null;
  const total = buckets.reduce((sum, [id]) => sum + values[id], 0);
  const links = buckets.map(([id, label]) => {
    const bar = el('span', { class: 'bucket-line', 'data-value': id });
    bar.style.width = (100 * values[id] / total) + '%';
    return link('#crawl-explorer?' + new URLSearchParams({ [key]: id }),
      [el('span', {}, label), el('span', { class: 'bucket-track', 'aria-hidden': 'true' }, bar),
        el('strong', {}, values[id].toLocaleString()), icon('chevron', 14)], 'inventory-bucket');
  });
  return el('section', { class: 'report-summary-block' }, el('h3', {}, title),
    el('p', { class: 'muted' }, counted(total, 'inventory URL'), key === 'statusClass' && ' · ' + t('Initial response')), links);
}

// The chart and All checks use the same rule outcomes. Page-level occurrences
// and repairs can group several checks and have different denominators.
function categoryIssues(entries) {
  const groups = new Map();
  for (const { categoryId, categoryName, status } of entries) {
    if (!categoryId || !['fail', 'warn'].includes(status)) continue;
    if (!groups.has(categoryId)) groups.set(categoryId, { id: categoryId, name: categoryName, fail: 0, warn: 0 });
    groups.get(categoryId)[status]++;
  }
  const total = group => group.fail + group.warn;
  const rows = [...groups.values()].sort((a, b) => total(b) - total(a) || b.fail - a.fail);
  if (!rows.length) return null;
  const scale = total(rows[0]);
  const chart = el('section', { class: 'report-category-chart' },
    el('h3', {}, t('Rules by category')),
    el('div', { class: 'category-key' },
      el('span', {}, rows.length > 5 ? t('Top 5 of {count} with issues', { count: countFormat.format(rows.length) }) : t('Categories with issues')),
      el('span', {}, t('Failed')), el('span', {}, t('Warnings'))));
  for (const { id, name, fail, warn } of rows.slice(0, 5)) {
    const bar = el('span', { class: 'category-distribution', 'aria-hidden': 'true' });
    for (const [status, value] of [['fail', fail], ['warn', warn]]) {
      const part = el('span', { 'data-tone': status });
      part.style.width = (100 * value / scale) + '%';
      bar.append(part);
    }
    const href = '#report-findings?' + new URLSearchParams({ status: 'issues', category: id });
    chart.append(el('a', { href }, el('span', {}, name), bar,
      el('strong', {}, fail, el('span', { class: 'sr-only' }, t(' failed'))),
      el('strong', {}, warn, el('span', { class: 'sr-only' }, t(warn === 1 ? ' warning' : ' warnings')))));
  }
  return chart;
}

function reportPriorities(entries, fixes) {
  const block = el('section', { class: 'report-summary-block report-triage' });
  const first = fixes.slice(0, 5);
  const rows = first.map(fix => ({
    symbol: fix.ruleId.startsWith('links-') ? 'link' : fix.ruleId.startsWith('core-') ? 'reports'
      : fix.ruleId.startsWith('images-') ? 'book' : needsReview(fix) ? 'help' : 'issues',
    href: fixHash(fix.ruleId), name: t(repairName(fix)), status: needsReview(fix) ? 'verify' : fix.status,
    label: needsReview(fix) ? t('Needs verification') : t(statusLabels[fix.status]),
    reason: needsReview(fix) ? t('Needs verification') : t(fix.priorityReason ?? ''),
    distribution: needsReview(fix) ? null : severityBreakdown(entries.find(entry => entry.id === fix.ruleId)?.row ?? {}, fix),
    reach: affectedReach(fix),
  }));
  mount(Priorities, { target: block, props: {
    heading: first.some(needsReview) ? t('Start here') : t('Start with these fixes'), rows,
  } });
  return block;
}

// Search only evidence loaded for this audit. No provider, network request or saved prompt.
function askReport(entries, fixes) {
  const target = el('section', { class: 'report-ask' });
  function preview(results, total, href) {
    if (total > results.length) results.push({
      title: t('First {count} of {total}', { count: countFormat.format(results.length), total: countFormat.format(total) }),
      detail: t(href === '#fix-queue' ? 'All issues' : 'Review all checks'), href,
    });
    return results;
  }
  function answer(question) {
    const query = searchable(question).replace(/[?؟？]+$/u, '');
    const matches = text => query === searchable(text).replace(/[?؟？]+$/u, '');
    if (matches(t('What should I fix first?')) || matches(t('Priority fixes'))) {
      return fixes.length ? preview(fixes.slice(0, 3).map(fix => ({
        href: fixHash(fix.ruleId), title: t(repairName(fix)),
        detail: [needsReview(fix) && t('Needs verification'), affectedReach(fix), t(fix.priorityReason)].filter(Boolean).join(' · '),
      })), fixes.length, '#fix-queue') : [{ title: t('No prioritized fixes'), href: '#report-findings' }];
    }
    const missing = matches(t('What was not measured?')) || matches(t('Not measured'));
    const rows = missing ? entries.filter(entry => entry.status === 'not-measured')
      : entries.filter(entry => query && (entry.haystack.includes(query) || entry.pageText.includes(query)));
    return preview(rows.slice(0, 5).map(entry => ({
      href: findingHash(entry.id), title: entry.name,
      detail: [t(statusLabels[entry.status]), findingMessage(entry.row) || reasons[entry.row.reason]].filter(Boolean).join(' · '),
    })), rows.length, missing ? '#report-findings?status=not-measured' : '#report-findings');
  }
  mount(Ask, { target, props: { answer } });
  return target;
}

function summaryLayout(host, widgets, ask) {
  const key = 'sonjoo.summary.layout';
  const defaults = Object.keys(widgets);
  let order = defaults.slice();
  const hidden = new Set();
  try {
    const saved = JSON.parse(localStorage.getItem(key));
    if (Array.isArray(saved?.order) && Array.isArray(saved.hidden)) {
      order = [...new Set([...saved.order.filter(id => defaults.includes(id)), ...defaults])];
      for (const id of saved.hidden) if (defaults.includes(id)) hidden.add(id);
    }
  } catch { /* The standard layout also works without storage. */ }

  const layout = el('div', { class: 'summary-layout' });
  const list = el('ol', { class: 'summary-options' });
  const status = el('p', { class: 'muted', role: 'status' });
  const reset = button(t('Reset layout'), () => {
    order = defaults.slice();
    hidden.clear();
    render(t('Default layout restored.'), true);
  });
  const editor = disclosure(t('Customize summary'),
    el('p', { class: 'muted' }, t('Show or move sections across reports in this browser. Exports stay the same.')),
    list, el('div', { class: 'row' }, reset, status));
  host.append(el('h2', { tabindex: '-1', class: 'sr-only' }, t('Summary')), editor, layout);

  function render(message, restore = false) {
    const support = layout.querySelector('.report-support');
    list.replaceChildren();
    layout.replaceChildren();
    for (const [index, id] of order.entries()) {
      const [label, node] = widgets[id];
      const show = el('input', { type: 'checkbox', checked: !hidden.has(id), 'aria-label': t('Show {label}', { label }) });
      show.onchange = () => {
        if (show.checked) hidden.delete(id);
        else hidden.add(id);
        render(t(show.checked ? '{label} added.' : '{label} hidden.', { label }));
        list.children[index].querySelector('input').focus();
      };
      const move = (delta, name) => {
        const target = index + delta;
        const control = button(t(name), () => {
          order.splice(target, 0, ...order.splice(index, 1));
          render(t('{label} moved to position {position}.', { label, position: target + 1 }));
          const row = list.children[target];
          const next = row.querySelectorAll('button')[delta < 0 ? 0 : 1];
          (next.disabled ? row.querySelector('button:enabled') : next).focus();
        });
        control.setAttribute('aria-label', t(delta < 0 ? 'Move {label} up' : 'Move {label} down', { label }));
        control.disabled = target < 0 || target >= order.length;
        return control;
      };
      list.append(el('li', {}, el('label', {}, show, el('span', {}, label,
        !node && el('small', { class: 'muted' }, t('Unavailable in this audit')))), move(-1, 'Up'), move(1, 'Down')));
      if (!node || hidden.has(id)) continue;
      node.dataset.widget = id;
      layout.append(node);
      if (id === 'repairs') {
        if (support) layout.append(support);
        layout.append(ask);
      }
    }
    if (hidden.has('repairs')) layout.append(ask);
    if (hidden.has('coverage') && widgets.coverage[1]) layout.append(disclosure(t('Review rule coverage'), widgets.coverage[1]));
    if (!message) return;
    status.textContent = message;
    try {
      if (restore) localStorage.removeItem(key);
      else localStorage.setItem(key, JSON.stringify({ order, hidden: [...hidden] }));
    } catch { status.textContent = t('Layout changed for this page only. Browser storage unavailable.'); }
  }
  render();
  return layout;
}

function reportSummary(host, context, entries, fixes) {
  const { result, audit } = context;
  const pages = result.coverage?.measured ?? result.crawledPages ?? audit?.pagesAudited;
  const count = (status) => entries.filter((entry) => entry.status === status).length;
  const score = result.overallScore;
  const withheld = scoreHeadlineWithheld(result);
  const reliability = result.scoreReliability;
  const provisional = provisionalScore(result);
  const bounds = conservativeScoreBounds(result);
  const insufficient = withheld || (reliability?.state === 'unavailable' && bounds != null) || bounds?.uninformative || provisional && !bounds;
  const measured = !withheld && !provisional && !bounds && Number.isFinite(score);
  const lowerScore = insufficient ? null : bounds?.lower;
  const status = result.completionState === 'completed-with-gaps' ? t('Completed with gaps') : null;
  const overview = el('section', { class: 'report-snapshot' });
  const failures = recordedOutcomeCount(result, 'measured', 'fail');
  const warnings = recordedOutcomeCount(result, 'measured', 'warn');
  const attempted = result.coverage?.attempted;
  const metrics = [{
    name: t('Pages checked'), value: pages, href: context.architectureAvailable ? '#crawl-explorer' : null,
    detail: Number.isFinite(attempted) && attempted !== pages ? t('{count} attempted', { count: attempted }) : null,
  }];
  for (const [name, outcome, scored] of [[t('Failed rules'), 'fail', failures], [t('Rules with warnings'), 'warn', warnings]]) {
    const diagnostic = recordedOutcomeCount(result, 'diagnostic', outcome);
    metrics.push({ name, value: count(outcome), href: '#report-findings?status=' + outcome,
      detail: scored != null ? t('Page results · {scored} scored · {diagnostic} diagnostic', { scored, diagnostic }) : null });
  }
  mount(Overview, { target: overview, props: {
    score: measured ? score : lowerScore ?? null, minimum: lowerScore != null, insufficient, metrics,
  } });
  if (lowerScore != null && bounds.lower !== bounds.upper) {
    const details = disclosure(t('Score details'),
      el('strong', {}, t('Estimated range'), ' ', el('bdi', { dir: 'ltr' }, `${bounds.lower}–${bounds.upper} / 100`), '.'),
      el('p', { class: 'muted' }, t('The summary shows the minimum score supported by this audit. Missing measurements may raise it.')));
    const links = el('div', { class: 'row' });
    for (const status of ['not-measured', 'unknown-applicability']) {
      const total = count(status);
      if (total) links.append(link('#report-findings?status=' + status, t(statusLabels[status]) + ' (' + total + ')'));
    }
    if (links.childElementCount) details.append(links);
    overview.append(details);
  }
  const mobile = result.coverage?.mobile;
  if (mobile?.enabled) {
    overview.append(el('p', { class: 'report-snapshot-note' },
      t('Mobile: {eligible} eligible pages · {attempted} attempts · {usable} usable · {failed} failed · {skipped} skipped', mobile),
      mobile.skipped > 0 && ' ' + t('(limit: {budget}, deadline: {deadline}, unavailable: {unavailable})', mobile.skippedByReason)));
  }
  const browser = result.coverage?.browser;
  if (browser?.notice) {
    overview.append(el('p', { class: 'report-snapshot-note' }, browser.notice,
      browser.state === 'partial' && ' ',
      browser.state === 'partial' && link('#report-findings', t('Review all checks'))));
  }
  if (status) {
    const gap = result.coverage?.failed ?? result.coverage?.notFetched;
    overview.append(el('p', { class: 'report-snapshot-note' },
      Number.isFinite(attempted) && Number.isFinite(pages) ? `${pages} of ${attempted} attempted pages were checked.`
        : Number.isFinite(gap) ? `${gap} pages could not be checked.` : status));
  }

  const priorities = reportPriorities(entries, fixes);
  const inventory = context.architectureAvailable && result.extras.crawlIndex.coverage;
  const http = inventoryBreakdown(inventory, 'statusClass', t('HTTP status'), statusClasses);
  if (http && inventory.statusClass.none) {
    const broken = entries.find(entry => entry.id === 'links-broken-internal' && entry.status === 'fail');
    http.append(el('p', { class: 'muted' }, t('A link check can record a response even if the page itself was not crawled.'),
      broken && ' ', broken && link(findingHash(broken.id), t('Review broken links'))));
  }
  const severity = el('div', { class: 'report-summary-column' }, categoryIssues(entries));
  if (entries.some(entry => entry.classification)) {
    const classes = Object.entries(classificationLabels).map(([value, name]) => {
      const count = entries.filter(entry => entry.classification === value).length;
      return [name, count ? el('a', { href: '#report-findings?classification=' + value,
        'aria-label': name + ' · ' + countFormat.format(count) }, countFormat.format(count)) : 0];
    });
    severity.append(el('section', { class: 'report-summary-block' }, el('h3', {}, t('Checks by classification')),
      descriptionList(classes, 'report-small-facts')));
  }
  const coverage = el('div', { class: 'report-summary-column' }, coverageBlock(context));
  if (failures != null && warnings != null) {
    const breakdown = (role) => `${counted(recordedOutcomeCount(result, role, 'fail'), 'failure')} · ${counted(recordedOutcomeCount(result, role, 'warn'), 'warning')}`;
    severity.append(el('section', { class: 'report-summary-block' }, el('h3', {}, t('Recorded outcomes')),
      (result.run?.scoringVersion ?? result.scoringVersion) >= 11
        ? el('p', { class: 'muted' }, t('These counts show finding severity. Scoring uses the evidence verified for each criterion.')) : null,
      descriptionList([[t('Scored checks'), breakdown('measured')], [t('Diagnostic checks'), breakdown('diagnostic')]], 'report-small-facts')));
  }
  if (reliability?.state) {
    const qualifier = {
      incomplete: withheld ? t('The available evidence cannot support an overall headline score.')
        : lowerScore != null ? null
        : t('Unresolved measurements may change the final result.'),
      unavailable: t('A score could not be calculated from the available evidence.'),
      'not-applicable': t('No scoring criterion applies to this evidence.'),
    }[reliability.state];
    const categoryCoverage = (result.categoryResults ?? []).filter(({ scoreCoverage }) => Number.isFinite(scoreCoverage?.categoryWeight))
      .map(({ categoryName, categoryId, scoreCoverage }) =>
        [categoryName ?? context.categoryNames.get(categoryId) ?? categoryId, `Weight ${scoreCoverage.categoryWeight} · measured ${scoreCoverage.measuredWeight} of ${scoreCoverage.applicableWeight} applicable criterion weight (${scoreCoverage.nominalWeight} nominal)`]);
    coverage.append(el('section', { class: 'report-summary-block' }, el('h3', {}, t('Score coverage')),
      qualifier ? el('p', { class: 'muted' }, qualifier) : null,
      reliability.crawlScopeLimited === true
        ? el('p', { class: 'muted' }, 'Coverage is limited to the recorded crawl.') : null,
      descriptionList([
        [t('Pages measured for scoring'), reliability.measuredPages],
        [t('Pages with verified eligibility blockers'), reliability.blockedPages],
        [t('Pages missing required measurements'), reliability.unmeasuredPages],
        [t('Pages with unknown applicability'), reliability.unknownApplicabilityPages],
        [t('Pages outside scoring scope'), reliability.notApplicablePages],
        [t('Measured category weight'), reliability.measuredCategoryWeight],
        [t('Applicable category weight'), reliability.applicableCategoryWeight],
        [t('Nominal category weight'), reliability.nominalCategoryWeight],
        [t('Provisional measured subset'), provisional && Number.isFinite(score) ? `${score} / 100` : null],
      ], 'report-small-facts'),
      categoryCoverage.length ? disclosure(t('Coverage by category'), descriptionList(categoryCoverage, 'report-small-facts')) : null));
  }
  const focusAreas = result.reportSummary?.focusAreas ?? [];
  if (focusAreas.length) {
    const focus = focusAreas.map((area) => {
      const name = t(area.name);
      if (Number.isFinite(area.score)) {
        const label = area.state === 'incomplete' ? ' (provisional)' : '';
        return [name, `${area.score}/100${label}`];
      }
      if (area.state === 'not-selected') return [name, t('Not selected')];
      if (area.state === 'not-applicable') return [name, t('Not applicable')];
      if (area.state !== 'evidence-only') return [name, t('Not measured')];
      const finding = entries.find((entry) => entry.categoryId === area.categoryId);
      return [name, finding
        ? el('a', { href: findingHash(finding.id), 'aria-label': `Evidence only. Review ${area.name} findings` }, 'Evidence only')
        : 'Evidence only'];
    });
    severity.append(el('section', { class: 'report-summary-block' }, el('h3', {}, t('Focus areas')),
      descriptionList(focus, 'report-small-facts')));
  }
  const cap = capBlock(context);
  if (cap) coverage.append(cap);

  const scope = result.extras?.crawlIndex?.scope?.mode;
  const run = { ...audit?.run, ...result.run };
  const rendering = run.renderingProfile;
  const categories = (run.categories ?? []).map((id) => context.categoryNames.get(id) ?? id).join(', ');
  const setup = descriptionList([
    [t('Scope'), scope === 'sitemap' ? t('XML sitemap') : scope === 'list' ? t('URL list') : typeof run.crawl === 'boolean' ? run.crawl ? t('Linked pages') : t('Single page') : null],
    [t('Crawl profile'), run.siteProfile?.name],
    [t('Page limit'), run.crawl ? run.maxPages : null], [t('Request timeout'), run.timeout ? `${run.timeout} ms` : null],
    [t('Crawl depth limit'), run.crawl && Number.isInteger(run.maxDepth) ? run.maxDepth : null],
    [t('Crawl time limit'), run.maxDuration ? `${run.maxDuration} s` : null],
    [t('Browser rendering'), browser?.state === 'disabled' ? t('Off') : browser
      ? `${browser.measured} with usable evidence · ${browser.attempted} attempted`
      : typeof run.measureCwv === 'boolean' ? run.measureCwv ? 'Requested' : t('Off') : null],
    ['Evidence scope', run.evidenceScope],
    ['Chromium profile', rendering ? 'Custom settings. Standard lab metrics were not measured.' : null],
    ['Capture time limit', rendering?.timeoutMs ? `${rendering.timeoutMs} ms` : null],
    ['Readiness selector', rendering?.readySelector],
    ['Isolated JavaScript rules', run.javascriptExtraction?.map(rule => rule.name).join(', ')],
    ['Authorized browser interactions', rendering?.interactions?.map(action => action.scroll ? 'Scroll ' + action.scroll + ' px' : 'Mouseover ' + action.mouseover).join(', ')],
    ['Wait after readiness', Number.isInteger(rendering?.settleMs) ? `${rendering.settleMs} ms` : null],
    ['Blocked resource types', rendering?.blockedResourceTypes?.join(', ')],
    ['Sitemap discovery', run.discoverSitemaps ? t('Enabled') : null],
    ['JavaScript URL discovery', run.discoverJavascript ? t('Enabled') : null],
    [t('Mobile attempts'), run.mobile && run.crawl ? (run.mobileBudget === 'all' ? t('All eligible pages') : run.mobileBudget ?? 25) : null],
    [t('Mobile parity'), run.mobile ? t('Enabled') : null], ['Interaction simulation', run.simulateInteraction ? t('Enabled') : null],
    ['Staging mode', run.staging ? t('Enabled') : null], ['Categories', categories],
  ], 'report-small-facts');
  const layout = summaryLayout(host, {
    score: [t('Score and totals'), overview],
    repairs: [t('Repair priorities'), priorities],
    http: [t('HTTP status'), http],
    indexability: [t('Indexability'), inventoryBreakdown(inventory, 'indexability', t('Indexability'), indexabilityNames)],
    severity: [t('Issue severity and focus areas'), severity.childElementCount ? severity : null],
    coverage: [t('Rule coverage'), coverage.childElementCount ? coverage : null],
  }, askReport(entries, fixes));
  if (layout.contains(priorities) && context.justCompleted && !context.saveFailed && !status && !result.extras?.fixValidation
      && !browser?.notice && (measured || lowerScore != null) && Number.isSafeInteger(pages) && pages > 0) {
    offerSupport(pages, priorities);
  }
  if (!context.retained) {
    const history = historyPanel(context);
    history.classList.add('report-disclosure');
    host.append(history);
  }
  if (!context.retained && safeAddress(result.url)) host.append(rankHistory(result.url));
  if (setup.childElementCount) host.append(disclosure(t('Audit setup'), setup));
  const simulation = result.extras?.crawl?.robotsSimulation;
  if (simulation) {
    const policy = (name, text, group) => el('section', {}, el('h4', {}, name + ' · group ' + (group ?? 'unknown')),
      el('pre', {}, text ?? t('Unavailable')));
    const decision = row => row ? row.state + (row.directive ? ' · ' + row.directive.name + ' ' + row.directive.value : '') : 'unknown';
    host.append(disclosure('Local robots.txt simulation',
      el('p', {}, simulation.discovered + ' discovered URLs · ' + (simulation.newlyAllowed ?? 'unknown') + ' newly allowed · ' +
        (simulation.newlyBlocked ?? 'unknown') + ' newly blocked'),
      policy(simulation.originalTruncated ? 'Original (truncated)' : t('Original'), simulation.original, simulation.originalMatchedGroup),
      policy('Simulated', simulation.simulated, simulation.simulatedMatchedGroup),
      el('ul', {}, ...simulation.examples.map(row => el('li', {}, row.url + ' · ' + decision(row.original) + ' → ' + decision(row.simulated))))));
  }
  const policy = run.effectiveConfig;
  if (policy?.ci) {
    const rules = policy.rules ?? {};
    const settings = descriptionList([
      ['Include rules', rules.enable?.join(', ') || t('All')],
      ['Exclude rules', rules.disable?.join(', ') || 'None'],
      ['Minimum score', policy.ci.fail_under],
      ['Minimum coverage', policy.ci.min_coverage + '%'],
      ['CI result', result.gate ? (result.gate.exitCode ? t('Failed') : t('Passed')) : t('Unavailable')],
      ...Object.entries(rules.override ?? {}).map(([id, value]) => [id, [
        value.priority === 'ignore' ? 'Hidden from fix queue' : value.priority ?? 'normal',
        classificationLabels[value.classification],
        value.fail_ci && 'Required in CI',
      ].filter(Boolean).join(' · ')]),
    ], 'report-small-facts');
    host.append(disclosure(t('Recorded rule and CI settings'), settings));
  }
  const membership = result.extras?.crawl?.sitemapAudit;
  if (membership) {
    const sitemap = result.coverage?.discovery?.sitemap;
    const dirs = sitemap?.directories;
    host.append(el('section', { class: 'report-example' }, el('h3', {}, 'Sitemap audit'),
      dirs && disclosure('Declared sitemap directories',
        el('p', {}, [dirs.distinct + ' distinct URLs', dirs.duplicates + ' duplicate entries', dirs.invalid + ' invalid',
          'Showing ' + dirs.groups.length + ' of ' + dirs.total + ' directories. Crawl outcomes are separate.'].join(' · ')),
        dirs.groups.map(group => disclosure(group.folder + ' · ' + group.distinct + t(' URLs'),
          el('p', {}, 'Estimated type · ' + group.estimatedType + ' · Duplicate entries · ' + group.duplicates),
          el('p', {}, group.members.length+' of '+group.distinct+' declared URLs'+(group.membersLimited?' · Limited sample':'')),
          el('pre', {}, group.members.join('\n')),
          el('button', { onclick: () => {
            const link = el('a', { download: 'sitemap-directory.json', href: URL.createObjectURL(new Blob([JSON.stringify(group,null,2)], { type:'application/json' })) });
            link.click();
            setTimeout(() => URL.revokeObjectURL(link.href), 1000);
          } }, group.membersLimited ? 'Export group sample' : 'Export directory URLs')))),
      el('p', {}, 'Only listed URLs were scheduled. Link reachability and orphan status were not assessed.'),
      descriptionList([['Sitemap collection', sitemap?.complete ? t('Complete') : 'Incomplete'],
        [t('Indexable'), membership.indexable], ['Missing (404 or 410)', membership.missing],
        [t('Redirects'), membership.redirected], ['Non-indexable', membership.nonIndexable],
        ['Unknown or unmeasured', membership.unknown], ['Out-of-scope entries', sitemap?.outOfScopeEntries]], 'report-small-facts'),
      sitemap?.gaps?.length || sitemap?.issues?.length ? disclosure('Sitemap collection details',
        el('pre', {}, JSON.stringify({ gaps: sitemap.gaps, issues: sitemap.issues }, null, 2))) : null));
  }
  const collection = result.extras?.crawl?.diagnostics;
  if (collection) host.append(disclosure(t('Collection details'), collectionDetails(collection)));
  const amp = result.extras?.ampValidation;
  if (amp?.samples?.length) host.append(disclosure('Official AMP validation',
    el('p', {}, `Showing ${amp.samples.length} of ${amp.total} observations. These diagnostics do not affect scoring.`),
    amp.samples.map(item => disclosure(`${item.status} · ${item.url}`,
      descriptionList([
        [t('HTTP status'), item.httpStatus], ['Validator revision', item.validatorRevision],
        ['Specification revision', item.specFileRevision], ['Total diagnostics', item.totalDiagnostics],
      ], 'report-small-facts'),
      (item.diagnostics ?? []).map(error => el('p', {},
        `${error.severity} · ${error.code} · Line ${error.line}, column ${error.column} · ${error.message}`))))));
  const pairs = result.extras?.slashVariants;
  if (pairs) host.append(disclosure('Trailing slash comparisons', el('div', {},
    pairs.length ? pairs.map(pair => disclosure(pair.withoutSlash.url + ' · ' + pair.state.replaceAll('-', ' '),
      el('pre', {}, JSON.stringify(pair, null, 2)))) : 'No eligible paths were observed.')));
  const skipped = result.extras?.linkExclusions;
  if (skipped) host.append(disclosure('Links excluded by selector', el('div', {},
    el('p', {}, `${skipped.occurrences} matching links. These exclusions do not indicate broken links. Showing up to 25 examples.`),
    skipped.missingRenderedPages > 0 && el('p', {}, `Partial count. Rendered HTML was unavailable for ${skipped.missingRenderedPages} pages.`),
    descriptionList(skipped.examples.map(item => [item.selector, `${item.source} · ${item.from} → ${item.target}`]), 'report-small-facts'))));
  const robots = result.extras?.robotsDiagnostics;
  if (result.extras?.missingRoutes?.length) host.append(disclosure('Missing-page probes',result.extras.missingRoutes.map(item =>
    disclosure((item.prefix || 'Probe') + ' · ' + (item.assessment || item.state),el('pre',{},JSON.stringify(item,null,2))))));
  const comparison = result.extras?.crawlerResponseComparison;
  if (robots || comparison) {
    const formatState = (state) => state?.replaceAll('-', ' ') ?? 'unavailable';
    const diagnostics = el('div', {});
    if (robots) {
      diagnostics.append(el('h3', {}, 'Robots.txt permissions'));
      if (robots.state !== 'observed') diagnostics.append(el('p', {}, 'Robots.txt policy could not be verified.'));
      if (robots.state === 'observed') diagnostics.append(el('p', {}, 'These rules describe crawl permissions. They do not confirm a visit or indexing.'));
      const decision = ({ state, matchedGroup, directive }) => [
        formatState(state), matchedGroup ? 'group ' + matchedGroup : 'no matching group',
        directive && 'line ' + directive.line + ' · ' + directive.name + ' ' + directive.value,
      ].filter(Boolean).join(' · ');
      const permissions = (robots.crawlerAccess ?? []).map(({ crawler, root, page, siteWideRestriction, recommendation }) => [
        crawler,
        el('div', {}, el('div', {}, 'Site root · ' + decision(root)),
          el('div', {}, 'Audited URL · ' + decision(page)),
          siteWideRestriction ? 'Site-wide block. ' : page.state === 'disallowed' ? 'Path blocked. ' : '',
          recommendation),
      ]);
      const notes = (robots.notes ?? []).map((note) => [
        `Line ${note.line} · ${note.directive}`, `${note.interpretation} ${note.recommendation}`,
      ]);
      diagnostics.append(descriptionList([...permissions, ...notes], 'report-small-facts'));
    }
    if (comparison) {
      diagnostics.append(el('h3', {}, 'Simulated crawler responses'),
        el('p', {}, 'These requests change the User-Agent header. They describe responses from this audit and do not verify how a real crawler fetched or indexed a page.'));
      const response = (sample) => [
        formatState(sample?.state), sample?.challengeEvidence, (sample?.hops ?? []).map(hop => [hop.status, hop.url, hop.location && '→ ' + hop.location, hop.observedAt].filter(Boolean).join(' ')).join(' · '),
        sample?.bodyState === 'unavailable' && 'response body unavailable',
      ].filter(Boolean).join(' · ');
      if (comparison.skippedReason) diagnostics.append(el('p', {}, `Some or all probes were skipped · ${formatState(comparison.skippedReason)}`));
      for (const sample of comparison.pages ?? []) {
        diagnostics.append(el('h4', {}, sample.url));
        if (sample.state !== 'complete') {
          diagnostics.append(el('p', {}, formatState(sample.state)));
        }
        if (!sample.browser) continue;
        diagnostics.append(descriptionList([
          ['Browser User-Agent', response(sample.browser)],
          ...sample.crawlers.map(({ crawler, userAgentMode, robots, observed, indexComparison, challengeScope, differentHttpPath, contentState, primaryTextChanges, recommendation }) => [
            userAgentMode === 'product-token-simulation' ? `${crawler} (product token)` : crawler,
            [`Robots policy: ${formatState(robots.state)}`, response(observed),
              indexComparison && 'Simulated indexing · ' + indexComparison,
              indexComparison && 'Visitor · ' + (sample.browser.indexDeclarations ? sample.browser.indexDeclarations.join(', ') || 'None recorded' : 'Unavailable or incomplete'),
              indexComparison && 'Crawler · ' + (observed.indexDeclarations ? observed.indexDeclarations.join(', ') || 'None recorded' : 'Unavailable or incomplete'),
              challengeScope && 'Likely challenge · ' + formatState(challengeScope),
              differentHttpPath && 'Observed HTTP path differs',
              (primaryTextChanges?.addedBlocks || primaryTextChanges?.removedBlocks)
                && `${primaryTextChanges.addedBlocks} text blocks added, ${primaryTextChanges.removedBlocks} removed`,
              contentState && 'Initial HTML · ' + formatState(contentState),
              ...(primaryTextChanges?.removedExamples ?? []).map(text => 'Removed: ' + text),
              ...(primaryTextChanges?.addedExamples ?? []).map(text => 'Added: ' + text),
              recommendation].filter(Boolean).join(' · '),
          ]),
        ], 'report-small-facts'));
      }
    }
    host.append(disclosure(t('Crawler diagnostics'), diagnostics));
  }
  if (result.page?.openGraph) {
    const row = { ...result.page, url: result.page.documentUrl ?? result.url, metaDescription: result.page.description };
    const tools = el('div', { class: 'stack' }, el('p', {}, row.openGraph));
    if (row.socialMeta) tools.append(button(t('Preview & edit'), async () => {
      const { socialPreview } = await import('./social.js');
      socialPreview(tools, { row, openGraph: row.openGraph, descriptionLimit: 300 });
    }));
    host.append(disclosure(t('Open Graph markup'), tools));
  }
  if (result.page?.customExtraction?.length) {
    host.append(disclosure(t('Custom extraction'), extractionEvidence(result.page.customExtraction)));
  }
  const answer = answerBlock(result.extras?.aeo);
  if (answer) host.append(answer);
  if (!context.retained && scope !== 'list' && context.id && !result.extras?.fixValidation) host.append(scheduleControl(context));
}

function searchable(value) {
  return String(value ?? '').toLocaleLowerCase().replace(/e[- ]+e[- ]+a[- ]+t/g, 'eeat').trim();
}

function brokenTargets(details) {
  return Array.isArray(details?.brokenLinks)
    ? details.brokenLinks.filter(target => target?.href && Number.isInteger(target.statusCode)) : [];
}

function reportEntries(context) {
  const entries = [];
  for (const category of context.result.categoryResults ?? []) {
    const categoryName = t(category.categoryName ?? context.categoryNames.get(category.categoryId) ?? category.categoryId);
    for (const row of category.results ?? []) {
      const metadata = context.ruleMetadata[row.ruleId];
      const name = t(issueAction(row) ?? row.ruleName ?? metadata?.name ?? row.ruleId);
      const status = ruleStatus(row);
      entries.push({
        row, metadata, id: row.ruleId, status, name,
        classification: defaultClass[status] && (row.classification ?? defaultClass[status]),
        categoryId: category.categoryId, categoryName,
        haystack: searchable([name, row.ruleName, row.ruleId, categoryName, row.message,
          row.ruleId === 'links-broken-internal' ? 'broken links' : '',
          ...brokenTargets(row.details).map(target => `${target.href} HTTP ${target.statusCode}`)].join(' ')),
        pageText: searchable([row.details?.pageUrl,
          ...(row.samplePages ?? []).map((page) => page.pageUrl)].join(' ')),
      });
    }
  }
  const rank = ['fail', 'warn', 'advisory', 'not-measured', 'unknown-applicability', 'pass', 'not-applicable'];
  return entries.sort((a, b) => rank.indexOf(a.status) - rank.indexOf(b.status)
    || (b.row.priority ?? 0) - (a.row.priority ?? 0) || a.name.localeCompare(b.name));
}

function structuredEvidence(details, translate = t) {
  const evidence = el('div', { class: 'report-evidence-facts' });
  if (!details) return evidence;
  const facts = descriptionList([
    [translate('Page type'), details.pageType], [translate('Manual review'), details.manualReview], ['Credentials', details.credentialEvidence],
    ['Google Search AI control', details.googleSearchAiControl], ['Direct /llms.txt', details.direct?.state],
  ], 'report-small-facts');
  if (facts.childElementCount) evidence.append(facts);
  if (Array.isArray(details.review?.targets) && details.review.targets.length) {
    evidence.append(el('h4', {}, translate('Elements to review')),
      el('ul', {}, ...details.review.targets.slice(0, 5).map(target => el('li', {}, el('code', { dir: 'ltr' }, target)))));
  }
  const structured = details.structuredData;
  if (structured) {
    const { jsonParsed, jsonErrors } = structured.syntax;
    evidence.append(el('section', {}, el('h4', {}, translate('Structured data')),
      el('p', {}, 'Schema.org ' + structured.schemaOrg + ' · Google Search Central ' + structured.googleSearchCentral),
      el('p', {}, 'JSON-LD scripts parsed ' + jsonParsed + ', errors ' + jsonErrors + '. HTML syntax unchecked. Actual search appearance is unknown.'),
      ...structured.entities.map(({ format, type, id, knownType, unknownProperties, search, advisory = [] }) =>
        disclosure([format, type, search.eligibility.replaceAll('-', ' ')].join(' · '), descriptionList([
          ['Known type', knownType ? translate('Yes') : translate('No')], ['Unknown properties', unknownProperties.join(', ')],
          ['Missing or invalid requirements', search.requiredIssues?.map(key => ({
            'mainEntity.name': 'mainEntity must be a Person or Organization with a name',
            recipeYield: 'Include a serving count in recipeYield when supplying calories (e.g. 4 or “4 servings”)',
            image: 'image must be an HTTP(S) URL or an ImageObject with a URL',
          })[key] ?? key).join(', ')],
          ['Unresolved requirements', search.unresolved?.join(', ')],
          ['Missing recommendations', search.missingRecommended?.join(', ')],
          ['Google Search Central', search.reference && address(search.reference)],
          ['@id', id && el('bdi', {}, id)],
          ...advisory.map(check => [el('span', {}, el('code', { dir: 'ltr' }, check.path),
            el('small', { class: 'muted' }, ' · Schema.org guidance')), el('div', {},
            [check.observed, ...check.types].join(' · '),
            el('p', {}, 'Domain (' + check.domain + ') · ' + check.expectedDomains.join(', ')),
            el('p', {}, 'Range (' + check.range + ') · ' + check.expectedRanges.join(', ')),
            address(check.reference))]),
        ], 'report-small-facts'))),
      structured.unsupported.length ? el('p', {}, structured.unsupported.join(', ')) : null,
      structured.truncated ? el('p', {}, 'Evidence limit reached. Some items were omitted.') : null));
  }
  const broken = brokenTargets(details);
  if (broken.length) {
    const targets = broken.map(({ href, statusCode }) =>
      el('li', {}, address(href), el('span', { class: 'muted' }, `HTTP ${statusCode}`)));
    evidence.append(el('section', { class: 'report-broken-targets' }, el('h4', {}, 'Broken link targets'), el('ul', {}, targets)));
  }
  if (details.pageType && details.signals?.length) {
    const list = el('ul', {});
    for (const signal of details.signals) {
      list.append(el('li', {}, typeof signal === 'string' ? signal : [signal.type, signal.value].filter(Boolean).join(' · ')));
    }
    evidence.append(list);
  }
  if (details.sources?.length) {
    const sources = el('ul', {});
    for (const source of details.sources) {
      sources.append(el('li', {}, source.label ? source.label + ' · ' : '', address(source.url)));
    }
    evidence.append(sources);
  }
  if (Array.isArray(details.access) && details.access.length) {
    const list = el('ul', { class: 'report-crawler-access' });
    for (const bot of details.access) {
      list.append(el('li', {}, el('strong', {}, [bot.provider, bot.token].filter(Boolean).join(' · ')),
        el('span', {}, [bot.purpose, bot.state, bot.directive ?? 'No matching directive'].filter(Boolean).join(' · '))));
    }
    evidence.append(disclosure('Crawler access by provider', list));
  }
  if (details.references?.length) {
    const list = el('ul', {});
    for (const reference of details.references) {
      list.append(el('li', {}, [reference.reference, reference.state].filter(Boolean).join(' · ')));
    }
    evidence.append(disclosure('/llms.txt references', list));
  }
  return evidence;
}

function inspectPageLink(context, entry, url, fixQueue) {
  if (!context.result.extras?.crawlIndex?.available || !safeAddress(url)) return null;
  const from = (fixQueue ? 'fix-' : 'finding-') + entry.id;
  return el('a', { href: urlDetailHref(url, from), class: 'report-inspect-url',
    'aria-label': t('Inspect URL') + ' ' + isolateLtr(url) }, t('Inspect URL'));
}

function evidencePages(context, entry, fixQueue, referring = false) {
  const { row } = entry;
  const wrapper = el('section', { class: 'report-evidence-pages' });
  if (!row.totalPages && !row.samplePages?.length && !row.details?.pageUrl) return wrapper;
  let offset = 0;
  let retryOffset = 0;
  let serial = 0;
  const size = 10;
  const pages = el('ul', { class: 'report-page-results', tabindex: '-1', 'aria-label': t('Page evidence') });
  const status = el('p', { class: 'muted report-inline-status', role: 'status' });
  const controls = el('div', { class: 'row report-pagination' });
  controls.hidden = true;
  const previous = loadButton(t('Previous pages'), () => Math.max(0, offset - size));
  const next = loadButton(t('Next pages'), () => offset + size);
  controls.append(previous, next);
  const review = loadButton(t('Load page-level evidence'), () => retryOffset);
  const loadButtons = [review, previous, next];
  const heading = el('h4', { tabindex: '-1' }, t('Pages checked by this rule'));
  const affected = el('input', { type: 'checkbox' });
  const affectedLabel = el('label', { class: 'report-check' }, affected, t('Issues only'));
  if (!['fail', 'warn'].includes(entry.status)) affectedLabel.hidden = true;
  affected.addEventListener('change', () => load(0));

  function loadButton(label, pageOffset) {
    return button(label, (event) => {
      if (!event.currentTarget.hasAttribute('aria-disabled')) load(pageOffset());
    });
  }

  function renderPages(results) {
    pages.replaceChildren();
    for (const page of results) {
      if (!page.pageUrl) continue;
      const item = el('li', {}, el('div', {}, address(page.pageUrl), statusChip(ruleStatus(page)),
        inspectPageLink(context, entry, page.pageUrl, fixQueue)));
      const scoringRole = scoringRoleLabels[page.scoringRole];
      if (scoringRole) item.append(el('small', { class: 'muted' }, scoringRole));
      const message = findingMessage(page);
      if (message) item.append(el('p', { class: 'muted', dir: 'auto' }, message));
      if (page.reason) item.append(el('p', { class: 'muted' }, reasons[page.reason] ?? page.reason.replaceAll('-', ' ')));
      const evidence = structuredEvidence(page.details);
      if (evidence.childElementCount) item.append(evidence);
      pages.append(item);
    }
  }

  async function load(start) {
    const request = ++serial;
    status.textContent = t('Loading page evidence…');
    for (const control of loadButtons) control.setAttribute('aria-disabled', 'true');
    const query = new URLSearchParams({ limit: size, offset: start });
    if (affected.checked) query.set('status', 'issues');
    try {
      const data = await api(`${context.base}/rules/${encodeURIComponent(entry.id)}/pages?${query}`);
      if (request !== serial) return;
      const moveFocus = loadButtons.includes(document.activeElement);
      offset = start;
      renderPages(data.pages ?? []);
      const total = data.total ?? 0;
      const end = offset + (data.pages?.length ?? 0);
      status.textContent = total ? `${offset + 1}–${end} of ${total} ${total === 1 ? 'page' : 'pages'}` : t('No matching page results.');
      previous.disabled = offset === 0;
      next.disabled = end >= total;
      controls.hidden = total <= size;
      review.hidden = true;
      if (moveFocus) (pages.childElementCount ? pages : heading).focus();
    } catch (error) {
      if (request !== serial) return;
      status.textContent = error.message || t('Could not load page evidence.');
      review.textContent = t('Retry loading page evidence');
      review.hidden = false;
      retryOffset = start;
    } finally {
      if (request === serial) {
        for (const control of loadButtons) control.removeAttribute('aria-disabled');
      }
    }
  }

  if (referring) {
    affected.checked = true;
    review.hidden = true;
    wrapper.append(review, status, pages, controls);
    const list = disclosure(t('Inspect referring pages'), wrapper);
    list.addEventListener('toggle', () => {
      if (list.open && !serial) load(0);
    });
    return list;
  }
  const samples = row.samplePages?.length ? row.samplePages
    : row.details?.pageUrl ? [{ pageUrl: row.details.pageUrl, status: row.status, scoringRole: row.scoringRole, advisory: row.advisory, reason: row.reason }] : [];
  renderPages(samples);
  if (samples.length) status.textContent = samples.length < (row.totalPages ?? samples.length)
    ? t(samples.length === 1 ? '{count} example page' : '{count} example pages', { count: samples.length }) : t('Page results');
  wrapper.append(heading, el('div', { class: 'row' }, review, affectedLabel),
    status, pages, controls);
  return wrapper;
}

// Keep the handoff independent of both dashboard and browser language.
const briefCount = (count, label) => Number.isFinite(count)
  ? `${count.toLocaleString('en-US')} ${label}${count === 1 ? '' : 's'}` : 'Count unavailable';

function copyBrief(context, fix, examplePage, recommendation, row) {
  const wrapper = el('div', { class: 'report-brief' });
  const feedback = el('p', { class: 'report-inline-status', role: 'status' });
  const output = el('pre', { tabindex: '0', lang: 'en', dir: 'ltr', 'aria-label': 'English brief' });
  output.hidden = true;
  const copy = button(t('Copy for writer or AI'), async () => {
    copy.disabled = true;
    feedback.textContent = t('Preparing English brief…');
    try {
      const rules = fix.affectedRuleIds ?? [fix.ruleId];
      const pageLimit = 100;
      const characterLimit = 64000;
      output.hidden = true;
      const shared = sharedTarget(fix);
      const siteWide = fix.targetScope === 'site';
      const title = repairName(fix);
      const distribution = severityBreakdown(row, fix, briefCount);
      const lines = [
        title !== fix.ruleName && title,
        `${fix.ruleName} (${fix.ruleId})`,
        `${distribution ?? statusLabels[fix.status] ?? fix.status} · ${affectedReach(fix, briefCount)}`
          + (Number.isFinite(fix.estimatedPoints) ? ` · ${fix.estimatedPoints} estimated points` : ''),
        fix.priorityReason && 'Priority · ' + fix.priorityReason,
        fix.whyItMatters && 'Why it matters · ' + fix.whyItMatters,
        shared && `Verified shared destination · ${shared.url} ${shared.finalUrl ? '→ ' + shared.finalUrl : '(HTTP ' + shared.statusCode + ')'}`,
        fix.hypothesis && 'Hypothesis · ' + fix.hypothesis,
        rules.length > 1 && 'Affected rules · ' + rules.join(', '),
        fix.evidence && (siteWide ? 'Site-wide evidence · ' : examplePage ? `Example from ${examplePage} · ` : 'Evidence · ') + fix.evidence,
        recommendation && (needsReview(fix) ? 'Needs verification · ' : 'Suggested fix · ') + recommendation,
        rules.length > 1 ? 'How to verify · Rerun the audit and check every affected rule against its original evidence.'
          : 'How to verify · Rerun this rule against the recorded scope and compare the findings.',
        !siteWide && 'Affected URLs and evidence',
      ].filter(Boolean);
      let characterCount = 0;
      let truncated = false;
      const seen = new Set();
      collect: for (const id of siteWide ? [] : rules) {
        for (let offset = 0; ;) {
          if (seen.size >= pageLimit) {
            truncated = true;
            break collect;
          }
          feedback.textContent = t('Preparing English brief…') + ' (' + seen.size + ')';
          const query = new URLSearchParams({ status: 'issues', limit: Math.min(50, pageLimit - seen.size), offset });
          const data = await api(`${context.base}/rules/${encodeURIComponent(id)}/pages?${query}`);
          for (const page of data.pages ?? []) {
            const key = id + '\n' + page.pageUrl;
            if (!page.pageUrl || seen.has(key)) continue;
            const url = rules.length > 1 ? id + ' · ' + page.pageUrl : page.pageUrl;
            const block = [`${url} · ${statusLabels[page.status] ?? page.status}${page.message ? ' · ' + page.message : ''}`];
            const evidence = structuredEvidence(page.details, text => text);
            for (const node of evidence.querySelectorAll('li, dd')) {
              block.push('  ' + [...node.childNodes].map(part => part.textContent.trim()).filter(Boolean).join(' · '));
            }
            const text = block.join('\n');
            characterCount += text.length + 1;
            if (characterCount > characterLimit || seen.size >= pageLimit) {
              truncated = true;
              break collect;
            }
            seen.add(key);
            lines.push(text);
          }
          const received = data.pages?.length ?? 0;
          offset += received;
          if (!received || offset >= data.total) break;
        }
      }
      const limitNote = truncated
        ? `Page evidence limited to ${pageLimit} rows or ${characterLimit.toLocaleString('en-US')} characters. ${briefCount(seen.size, 'row')} included. See the report for more.`
        : '';
      if (truncated) lines.push(limitNote);
      output.textContent = lines.join('\n');
      output.hidden = false;
      try {
        await navigator.clipboard.writeText(output.textContent);
        feedback.textContent = t('English brief copied.');
      } catch {
        feedback.textContent = t('Select the English brief below to copy it.');
      }
      if (truncated) feedback.append(' ', limitNote);
    } catch (error) {
      feedback.textContent = error.message || t('Could not prepare the English brief.');
    } finally {
      copy.disabled = false;
    }
  }, 'inline-action');
  wrapper.append(copy, feedback, output);
  return wrapper;
}

function issueDetails(context, entry, fix, fixQueue) {
  // Aggregates can retain a different page than the prioritized example.
  const example = needsReview(fix) || fix?.priorityReason ? fix.evidencePageUrl : null;
  const row = example && example !== entry.row.details?.pageUrl
    ? { ...entry.row, details: null, message: fix.evidence, reason: null } : entry.row;
  const reach = fix ?? context.fixesByRule.get(entry.id) ?? row;
  const distribution = reach.targetScope === 'site' ? null : severityBreakdown(row, fix);
  const heading = el('h3', {
    tabindex: '-1', id: (fixQueue ? 'fix-' : 'finding-') + entry.id,
  }, entry.name);
  const panel = el('div', { class: 'report-issue-details' }, heading,
    el('div', { class: 'row report-issue-meta' },
      needsReview(fix) ? el('strong', {}, t('Needs verification')) : distribution ? el('span', {}, distribution) : statusChip(entry.status),
      entry.classification && entry.classification !== defaultClass[entry.status]
        && el('span', {}, t('Classified as ') + classificationLabels[entry.classification]),
      el('span', { class: 'muted' }, entry.categoryName), el('code', {}, entry.id),
      fix && !issueAction(fix) && entry.name !== fix.ruleName && el('span', { class: 'muted' }, fix.ruleName),
      fix && priorityLabels[fix.priority] && el('span', { class: 'muted' }, priorityLabels[fix.priority]),
      scoringRoleLabels[fix?.scoringRole ?? row.scoringRole]
        && el('span', { class: 'muted' }, scoringRoleLabels[fix?.scoringRole ?? row.scoringRole])));
  const evidenceOnly = context.evidenceCategories.has(entry.categoryId);
  const architectureIssue = architectureIssues[entry.id];
  let architectureFilter = architectureIssue ? { issue: architectureIssue } : null;
  if (entry.id === 'links-orphan-pages') {
    if (row.details?.pageUrl) architectureFilter = { url: row.details.pageUrl };
    else if (entry.status === 'fail') architectureFilter = { issue: 'orphan' };
  }
  const examplePage = example ?? ((row.measuredPages ?? row.totalPages) > 1 ? row.details?.pageUrl : null);
  const message = row.message ? findingMessage(row) : t(fix?.evidence ?? entry.metadata?.description);
  const brokenLinkFix = entry.id === 'links-broken-internal' && entry.status === 'fail'
    ? 'Update each source link to a working internal URL, or restore the missing target. Rerun the same audit to verify the fix.' : '';
  const performanceAdvice = {
    'cwv-fcp': 'Review the initial HTML response time and render-blocking stylesheets. Compare First Contentful Paint again with the same browser settings.',
    'cwv-lcp': 'Identify the largest visible element and check when its resource starts loading. Compare Largest Contentful Paint with the same browser settings.',
  };
  const recommendation = issueAdvice(row, ((fix?.sharedCause || fix?.hypothesis || fix?.affectedRuleIds?.length > 1 || needsReview(fix)) && fix.recommendation)
    || row.details?.recommendation || row.details?.suggestion || brokenLinkFix
    || (['warn', 'fail'].includes(entry.status) && performanceAdvice[entry.id]) || fix?.recommendation || (!evidenceOnly && entry.metadata?.fix));
  const destinations = destinationCounts(reach);
  const scoreMetadata = reach.targetScope === 'site' ? [
    [t('Affected targets across site'), reach.affectedUrls ?? t('Unknown')],
    [t('URLs checked'), reach.checkedUrls ?? t('Unknown')],
  ] : [
    [sharedTarget(reach) || destinations ? t('Referring pages') : fixQueue ? t('Observed affected URLs') : t('Affected pages'),
      fixQueue ? reach.affectedUrls : row.affectedPages ?? reach.affectedUrls],
    [destinations?.sampled ? t('Broken destinations in sample') : t('Broken destinations'), destinations?.observed],
    [t('Pages measured'), row.measuredPages],
  ];
  const metadata = descriptionList(evidenceOnly ? [[t('Pages with observations'), row.measuredPages]] : scoreMetadata,
    'report-small-facts');
  const actions = el('div', { class: 'row issue-actions' });
  const related = el('div', { class: 'row issue-links' });
  panel.append(actions);
  if (metadata.childElementCount) panel.append(metadata);
  if (!context.retained) panel.append(historyPanel(context,entry.id));
  if (destinations?.sampled) panel.append(el('p', { class: 'muted' },
    t('Only some link targets were recorded. The total number of broken destinations is unknown.')));
  if (fix?.priorityReason) panel.append(el('p', { dir: 'auto' }, t(fix.priorityReason)));
  if (recommendation && !['pass', 'not-applicable'].includes(entry.status)) {
    panel.append(el('section', { class: 'report-recommendation suggested-fix' },
      el('h4', {}, needsReview(fix) ? t('What to check') : evidenceOnly ? t('Guidance') : t('Suggested fix')), el('p', { dir: 'auto' }, t(recommendation))));
  }
  if (fix?.whyItMatters && !fix.whyItMatters.startsWith('This condition affects a technical check')) panel.append(el('section', { class: 'report-recommendation' },
    el('h4', {}, t('Why it matters')), el('p', { dir: 'auto' }, t(fix.whyItMatters))));
  const cause = sharedTarget(fix);
  const referring = cause && fix.affectedRuleIds?.length === 1;
  if (cause) {
    panel.append(el('section', { class: 'report-example' }, el('h4', {}, t('Verified shared destination')),
      sharedDestination(fix),
      el('p', {}, address(cause.url), cause.finalUrl ? ' redirects to ' : ` returned HTTP ${cause.statusCode}.`, cause.finalUrl && address(cause.finalUrl)),
      referring && evidencePages(context, entry, fixQueue, true)));
  }
  if (fix?.hypothesis) panel.append(el('p', { class: 'report-example' }, 'Hypothesis · ' + fix.hypothesis));
  if (fix?.affectedRuleIds?.length > 1) {
    panel.append(el('section', { class: 'report-example' }, el('h4', {}, t('Affected rules and evidence')),
      el('ul', {}, ...fix.affectedRuleIds.map((id) => el('li', {}, link(findingHash(id), id)))),
      el('ul', {}, ...(fix.affectedUrlExamples ?? []).map(url =>
        el('li', {}, address(url), ' ', inspectPageLink(context, entry, url, fixQueue)))),
      el('p', {}, t('These are sample source URLs. Check each affected rule after the repair. Estimated gains may overlap.'))));
  }
  const observation = examplePage ? el('section', { class: 'report-example' },
    el('h4', {}, t('Evidence from one checked page')), el('div', { class: 'row' },
      address(examplePage), inspectPageLink(context, entry, examplePage, fixQueue))) : panel;
  if (translated) {
    const explanation = {
      fail: t('This check failed. Review the page evidence and affected URLs before making changes.'),
      warn: t('Review this warning against the purpose of the page.'),
      pass: t('The recorded evidence meets the criteria for this check.'),
      advisory: t('This observation alone does not confirm an error.'),
      'not-measured': t('There is insufficient evidence to assess this check.'),
    }[entry.status];
    if (explanation) observation.append(el('p', {}, entry.name, ' — ', explanation));
  }
  if (message) observation.append(el('p', { class: 'report-issue-message', dir: 'auto' }, message));
  if (row.reason) {
    observation.append(el('p', { class: 'muted' }, reasons[row.reason] ?? row.reason.replaceAll('-', ' ')));
  }
  const evidence = structuredEvidence(row.details);
  if (evidence.childElementCount) observation.append(evidence);
  if (row.details && Object.keys(row.details).length) {
    const technical = disclosure(t('Technical evidence'));
    technical.addEventListener('toggle', () => {
      if (!technical.open || technical.childElementCount > 1) return;
      const json = JSON.stringify(row.details, null, 2);
      technical.append(el('pre', { tabindex: '0', 'aria-label': t('Technical evidence') },
        json.length > 20000 ? json.slice(0, 20000) + '\nFull evidence is available in the JSON export.' : json));
    });
    observation.append(technical);
  }
  if (observation !== panel) panel.append(observation);
  panel.append(related);
  const diagnosticIssue = row.scoringRole === 'diagnostic' && ['fail', 'warn'].includes(entry.status);
  if (fixQueue ? fix : diagnosticIssue || context.fixesByRule.has(entry.id)) {
    const validate = fixValidationAction(context, { ruleId: entry.id }, needsReview(fix) ? t('Recheck after changes') : t('Validate fix'));
    if (validate) {
      if (fix?.affectedRuleIds?.length > 1) panel.append(el('p', { class: 'muted' },
        t('Validate fix checks only {rule}. Rerun the audit to verify the whole group.', { rule: entry.id })));
      validate.querySelector('summary').after(el('p', { class: 'muted' },
        t('After updating the site, review the scope and start validation to compare the new evidence with this report.')));
      actions.append(validate);
    }
  }
  if (row.advisory || ['fail', 'warn'].includes(entry.status)) {
    const downloadIssue = (title, format) => link(`${context.base}/export?${new URLSearchParams({ format, ruleId: entry.id })}`, title);
    const type = row.advisory ? 'Evidence' : t('Issue');
    const exports = reportMenu(el('summary', { class: 'button' }, `${t('Export')} ${type.toLowerCase()}`));
    exports.append(el('ul', { class: 'report-download-menu' }, el('li', {}, downloadIssue(`${type} Excel workbook`, 'xlsx'))));
    context.pdfAvailable.then(available => {
      if (available) exports.querySelector('ul').append(el('li', {}, downloadIssue(`${type} PDF`, 'pdf')));
    });
    if (entry.id === 'links-broken-internal' && context.architectureAvailable) {
      exports.querySelector('ul').append(el('li', {}, link(context.base + '/crawl?export=broken-inlinks', t('All broken inlinks CSV'))));
    }
    actions.append(exports);
  }
  if (fixQueue && fix) {
    if (Number.isFinite(fix.estimatedPoints)) panel.append(disclosure(t('Estimated score impact'),
      el('p', {}, `The estimated score loss in this audit is ${counted(fix.estimatedPoints, 'point')}. The next score depends on the next audit’s measurements.`)));
    actions.append(copyBrief(context, fix, fix.evidencePageUrl, recommendation, row));
    related.append(link(findingHash(entry.id), [t('Review finding evidence'), icon('arrow', 14)]));
  } else {
    related.append(link(findingHash(entry.id), t('Link to this finding')));
  }
  if (context.architectureAvailable && architectureFilter && ['fail', 'warn'].includes(entry.status)) {
    related.append(link(siteArchitectureHref(architectureFilter), [t('View in Site Architecture'), icon('arrow', 14)]));
  }
  if (!referring) {
    const pages = evidencePages(context, entry, fixQueue);
    if (pages.childElementCount) panel.append(pages);
  }
  return { panel, heading };
}

function issueWorkspace(host, context, entries, fixes, fixQueue, priorityTab) {
  const heading = el('h2', { class: 'sr-only' }, fixQueue ? priorityTitle(fixes) : t('All checks'));
  const unavailable = el('p', { class: 'report-snapshot-note', role: 'status', hidden: true },
    fixQueue ? t('This fix is unavailable in this report. Choose a fix below.')
      : t('This finding is unavailable in this report. Choose a rule below.'));
  host.append(heading, unavailable);
  const redirects=context.result.extras?.crawlIndex?.coverage?.redirects;
  if (fixQueue && redirects?.targets) host.append(el('a', { href: '#crawl-explorer' },
    t('{pages} referring pages · {targets} redirecting destinations · Review redirecting links in Pages',
      { pages: redirects.referrers, targets: redirects.targets })));
  const scoreCap = context.result.scoreCap ?? context.result.extras?.scoreCap;
  if (fixQueue && scoreCap?.caps?.length) {
    const limit = scoreCap.caps.filter((cap) => Number.isFinite(cap.ceiling))
      .reduce((lowest, cap) => lowest && lowest.ceiling <= cap.ceiling ? lowest : cap, null);
    if (limit) host.append(el('p', { class: 'report-snapshot-note' },
      `Foundational score ceiling ${limit.ceiling}/100.`, limit.reason ? ` ${limit.reason}` : ''));
  }
  const byRule = new Map(entries.map((entry) => [entry.id, entry]));
  const { fixesByRule } = context;
  const source = fixQueue ? fixes.map((fix, index) => ({
    row: {}, ...byRule.get(fix.ruleId), id: fix.ruleId, status: fix.status, rank: index + 1,
    classification: defaultClass[fix.status] && (fix.classification ?? byRule.get(fix.ruleId)?.classification ?? defaultClass[fix.status]),
    name: t(repairName(fix)), categoryName: t(fix.categoryName),
    haystack: (fix.affectedRuleIds ?? [fix.ruleId]).map(id => byRule.get(id)?.haystack).join(' '),
  })) : entries;
  const sort = el('select', {}, new Option(t('Priority'), ''), new Option(t('Clicks'), 'clicks'), new Option(t('Impressions'), 'impressions'));
  const searchNote = el('p', { class: 'muted', role: 'status', hidden: true });
  let exposure;
  let performance;
  async function sortRepairs() {
    sort.disabled = true;
    searchNote.hidden = !sort.value;
    if (sort.value) {
      searchNote.textContent = t('Opening Search Console data…');
      try {
        performance ??= (await api(context.base + '/crawl?view=search-repairs')).performance;
        if (!performance?.repairs) {
          sort.value = '';
          searchNote.textContent = t('Search Console and full page evidence are required.');
        } else {
          exposure ??= repairExposure(performance, fixes);
          searchNote.textContent = [performance.source, t('Critical issues stay first. Unmatched pages have unknown traffic.'), performance.note].join(' ');
        }
      } catch (error) {
        sort.value = '';
        searchNote.textContent = error.message;
      }
    }
    sort.disabled = false;
    selectedHeading = null;
    applyFilters();
  }
  const matrix = fixQueue && fixes.length ? repairMatrix(fixes, context.estimates, fixHash, findingHash) : null;
  const workbench = el('div', { class: 'report-workbench' });
  const index = el('section', { class: 'report-issue-index', 'aria-label': fixQueue ? t('Priority fixes') : t('Rules') });
  const inspector = el('section', { class: 'report-inspector', 'aria-label': t('Rule evidence') });
  const back = link(fixQueue ? '#fix-queue' : '#report-findings',
    fixQueue ? t('Back to fixes') : t('Back to all checks'), 'button report-issue-back');
  const narrow = matchMedia('(max-width: 920px)');
  const items = el('ul', { class: 'report-issue-list' });
  const count = el('p', { class: 'muted report-list-count', role: 'status' });
  const pages = el('nav', { class: 'row report-pagination', 'aria-label': fixQueue ? t('Prioritized fix pages') : t('Finding pages') });
  const search = el('input', { type: 'search', maxlength: 300, placeholder: t('Rule, URL, status code or message') });
  const category = el('select', {}, el('option', { value: '' }, t('All categories')));
  const classification = el('select', {}, el('option', { value: '' }, t('All classes')),
    ...Object.entries(classificationLabels).map(([value, name]) => el('option', { value }, name)));
  const status = el('select', {}, ...(fixQueue
    ? [['all', t('All outcomes')], ['fail', t('Failures')], ['warn', t('Warnings')]] : [
    ['issues', t('Failed or warned')], ['all', t('All rules')], ['fail', t('Failures')], ['warn', t('Warnings')],
    ...['pass', 'not-measured', 'not-applicable', 'unknown-applicability', 'advisory'].map(value => [value, t(statusLabels[value])]),
  ]).map(([value, name]) => el('option', { value }, name)));
  const defaultStatus = 'all';
  status.value = defaultStatus;
  const filter = el('section', { class: 'report-issue-filter', 'aria-label': fixQueue ? t('Filter repairs') : t('Filter findings') });
  let offset = 0;
  let selected = '';
  let selectedHeading = null;
  let matching = [];
  function rememberFilters() {
    // Keep searches scoped to this history entry and out of shared URLs.
    const hash = decodeHash();
    const detail = fixQueue ? hash.startsWith('fix-') && hash !== 'fix-queue' : hash.startsWith('finding-');
    const href = detail && selected ? (fixQueue ? fixHash(selected) : findingHash(selected)) : location.hash;
    history.replaceState({ investigation: { search: search.value, category: category.value, classification: classification.value,
      status: status.value, offset, selected } }, '', href);
  }
  function changePage(step) {
    offset += step * pageSize;
    renderList();
    rememberFilters();
    items.scrollTop = 0;
    const first = items.querySelector('.report-issue-row');
    first?.focus({ preventScroll: true });
    first?.scrollIntoView({ block: 'center' });
  }
  const previous = button(fixQueue ? t('Previous fixes') : t('Previous rules'), () => changePage(-1));
  const next = button(fixQueue ? t('Next fixes') : t('Next rules'), () => changePage(1));
  const clear = button(t('Reset filters'), () => {
    search.value = '';
    category.value = classification.value = '';
    status.value = defaultStatus;
    sort.value = '';
    searchNote.hidden = true;
    selectedHeading = null;
    applyFilters();
    search.focus();
  }, 'inline-action');
  pages.append(previous, next);

  function applyFilters() {
    filterNote.hidden = true;
    if (!fixQueue && location.hash.startsWith('#report-findings?')) {
      const current = new URLSearchParams(location.hash.split('?')[1]);
      if (search.value || (current.get('status') ?? defaultStatus) !== status.value || (current.get('category') ?? '') !== category.value
        || (current.get('classification') ?? '') !== classification.value) {
        history.replaceState(null, '', '#report-findings');
      }
    }
    calculate();
    offset = 0;
    if (!matching.some((entry) => entry.id === selected)) {
      selected = '';
      if (decodeHash().startsWith(fixQueue ? 'fix-' : 'finding-')) history.replaceState(null, '', fixQueue ? '#fix-queue' : '#report-findings');
    }
    renderList();
    rememberFilters();
  }

  function calculate() {
    const query = searchable(search.value);
    matching = [];
    const pageMatches = [];
    for (const entry of source) {
      if (classification.value && classification.value !== entry.classification) continue;
      if (category.value && entry.categoryId !== category.value) continue;
      if (status.value === 'issues' ? !['fail', 'warn'].includes(entry.status)
        : status.value !== 'all' && entry.status !== status.value) continue;
      if (!query || entry.haystack?.includes(query) || searchable(entry.name).includes(query)
          || needsReview(fixesByRule.get(entry.id)) && 'needs verification'.includes(query)) matching.push(entry);
      else if (entry.pageText?.includes(query)) pageMatches.push(entry);
    }
    // A common sample URL (for example /broken) should not drown out an exact issue match.
    if (!matching.length) matching = pageMatches;
    if (sort.value && exposure) {
      const traffic = entry => {
        const score = exposure.scores.get(entry.id);
        return score?.pages.length ? score[sort.value] : -1;
      };
      const critical = entry => Number(Boolean(fixesByRule.get(entry.id)?.priorityReason));
      matching.sort((a, b) => critical(b) - critical(a) || traffic(b) - traffic(a));
    }
    matrix?.update(matching.map(entry => fixesByRule.get(entry.id)));
    clear.disabled = !sort.value && !query && !category.value && !classification.value && status.value === defaultStatus;
  }

  function renderList() {
    const showing = matching.slice(offset, offset + pageSize);
    if (!showing.some((entry) => entry.id === selected)) selected = showing[0]?.id ?? '';
    items.replaceChildren();
    const label = fixQueue ? fixes.some(needsReview) ? 'issues' : 'fixes' : 'rules';
    const noun = matching.length === 1 ? label === 'issues' ? 'issue' : 'fix' : label;
    count.textContent = matching.length > pageSize
      ? t('{range} of {count} ' + label, { range: isolateLtr((offset + 1) + '–' + (offset + showing.length)), count: matching.length })
      : fixQueue ? t('{count} prioritized ' + noun, { count: matching.length })
        : t('{count} of {total} rules shown', { count: matching.length, total: entries.length });
    if (!fixQueue) priorityTab.href = fixesByRule.has(selected) ? fixHash(fixesByRule.get(selected).ruleId) : '#fix-queue';
    for (const entry of showing) {
      const fix = fixesByRule.get(entry.id);
      const anchor = el('a', { class: 'report-issue-row', href: fixQueue ? fixHash(entry.id) : findingHash(entry.id) });
      if (entry.id === selected && !workbench.hasAttribute('data-missing-issue')) {
        anchor.setAttribute('aria-current', 'true');
      }
      const details = el('span', { class: 'report-issue-row-main' }, el('strong', {}, entry.name),
        el('small', {}, needsReview(fix) ? t('Needs verification') : entry.categoryName,
          entry.classification && entry.classification !== defaultClass[entry.status] && ' · ' + classificationLabels[entry.classification]));
      const distribution = severityBreakdown(entry.row, fixQueue || fix?.targetScope === 'site' ? fix : null);
      anchor.append(details);
      if (!needsReview(fix)) anchor.append(distribution
        ? el('small', { class: 'report-issue-distribution' }, distribution) : statusChip(entry.status));
      if (fixQueue && fix) {
        const position = sort.value ? offset + items.children.length + 1 : entry.rank;
        const rank = el('span', { class: 'report-issue-rank', 'aria-label': t('Priority ') + position }, position);
        if (sort.value && exposure) {
          const score = exposure.scores.get(entry.id);
          if (score) details.append(el('small', {}, t('Matched pages'), ' · ', score.pages.length, ' / ', fix.affectedUrls ?? '—',
            score.pages.length ? ' · ' + score[sort.value] + ' ' + t(sort.value === 'clicks' ? 'Clicks' : 'Impressions') : ''));
        }
        anchor.prepend(rank);
        anchor.append(el('small', { class: 'report-issue-points' },
          affectedReach(fix)));
      }
      items.append(el('li', {}, anchor));
    }
    const empty = !showing.length;
    workbench.toggleAttribute('data-has-entries', !empty);
    if (empty) workbench.removeAttribute('data-detail-active');
    items.hidden = empty;
    pages.hidden = matching.length <= pageSize;
    previous.disabled = offset <= 0;
    next.disabled = offset + pageSize >= matching.length;
    if (empty) {
      selectedHeading = null;
      inspector.replaceChildren(emptyState(fixQueue ? clear.disabled ? t('No prioritized fixes') : t('No matching fixes') : t('No findings match these filters'),
        fixQueue && clear.disabled ? t('Review All checks for everything Sonjoo measured.') : t('Change the search or reset your filters.'),
        fixQueue && clear.disabled && link('#report-findings', t('Open all checks'), 'button')));
      return;
    }
    if (selectedHeading?.id === (fixQueue ? 'fix-' : 'finding-') + selected) return;
    const current = showing.find((entry) => entry.id === selected);
    const fix = fixesByRule.get(current.id);
    const { panel, heading: detailHeading } = issueDetails(context, current, fixQueue || needsReview(fix) ? fix : null, fixQueue);
    if (sort.value && exposure && fix) {
      const detail = exposure.detail(fix, sort.value);
      if (detail) detailHeading.after(detail);
    }
    selectedHeading = detailHeading;
    inspector.replaceChildren(back, panel);
  }

  const options = new Map(source.filter(entry => entry.categoryId).map(entry => [entry.categoryId, entry.categoryName]));
  for (const [id, label] of [...options].sort((a, b) => a[1].localeCompare(b[1]))) {
    category.append(el('option', { value: id }, label));
  }
  const field = (label, input) => el('label', { class: 'field' }, el('span', {}, label), input);
  filter.append(field(fixQueue ? t('Search ') + priorityTitle(fixes).toLowerCase() : t('Search findings'), search),
    field(t('Category'), category), field(t('Status'), status), field(t('Classification'), classification));
  search.addEventListener('input', applyFilters);
  category.addEventListener('change', applyFilters);
  classification.addEventListener('change', applyFilters);
  status.addEventListener('change', applyFilters);
  if (fixQueue && fixes.length) {
    sort.onchange = sortRepairs;
    filter.append(field(t('Sort repairs by'), sort));
  }
  filter.append(clear, searchNote);
  index.append(count, items, pages);
  if (matrix) filter.append(matrix.panel);
  workbench.append(filter, index, inspector);
  host.append(workbench);
  if (fixQueue && context.result.reportSummary?.lostPointsByCategory?.length) {
    const breakdown = context.result.reportSummary.lostPointsByCategory.map((row) =>
      [row.categoryName, row.estimatedPoints + ' pts']);
    host.append(disclosure(t('Estimated points lost by category'), descriptionList(breakdown, 'report-small-facts')));
  }
  const filterNote = el('p', { class: 'report-snapshot-note', role: 'status', hidden: true });
  workbench.before(filterNote);
  function restoreFilters(saved) {
    search.value = saved?.search ?? '';
    const unavailable = saved?.category && !options.has(saved.category);
    filterNote.hidden = !unavailable;
    if (unavailable) filterNote.textContent = t('The selected category is unavailable in this audit. Showing all categories with your other filters.');
    category.value = unavailable ? '' : saved?.category ?? '';
    classification.value = saved?.classification ?? '';
    status.value = saved?.status ?? defaultStatus;
    selected = saved?.selected ?? '';
    calculate();
    offset = saved?.offset < matching.length ? saved.offset : 0;
    renderList();
  }
  restoreFilters(history.state?.investigation);
  window.addEventListener('popstate', event => {
    // Two entries can have the same hash but different searches and pages.
    const saved = event.state?.investigation;
    if (saved && reportSection(decodeHash())[0] === host.id) restoreFilters(saved);
  });

  narrow.addEventListener('change', ({ matches }) => {
    if (!matches || !selected || workbench.hasAttribute('data-detail-active')
      || !inspector.contains(document.activeElement)) return;
    workbench.setAttribute('data-detail-active', '');
    history.replaceState(history.state, '', fixQueue ? fixHash(selected) : findingHash(selected));
  });

  return (ruleId, focus, hash) => {
    if (hash === 'fix-queue?all') {
      history.replaceState(null, '', '#fix-queue');
      search.value = category.value = classification.value = selected = '';
      status.value = defaultStatus;
      applyFilters();
    }
    if (!fixQueue && hash.startsWith('report-findings?') && !history.state?.investigation) {
      const filters = new URLSearchParams(hash.slice(hash.indexOf('?') + 1));
      search.value = '';
      classification.value = filters.get('classification') ?? '';
      category.value = filters.get('category') ?? '';
      if (!category.value) category.value = '';
      status.value = filters.get('status') ?? 'all';
      applyFilters();
    }
    if (fixQueue && ruleId) ruleId = fixesByRule.get(ruleId)?.ruleId ?? ruleId;
    const wanted = ruleId && source.find((entry) => entry.id === ruleId);
    const missing = Boolean(ruleId && !wanted);
    const wasMissing = workbench.hasAttribute('data-missing-issue');
    workbench.toggleAttribute('data-missing-issue', missing);
    unavailable.hidden = !missing;
    if (missing) {
      workbench.removeAttribute('data-detail-active');
      renderList();
      return false;
    }
    if (!ruleId) {
      const wasActive = workbench.hasAttribute('data-detail-active');
      workbench.removeAttribute('data-detail-active');
      if (wasMissing) renderList();
      if (!wasActive || !narrow.matches || !focus) return false;
      const opener = items.querySelector('[aria-current]');
      if (!opener) return false;
      opener.focus({ preventScroll: true });
      opener.scrollIntoView({ block: 'center' });
      return true;
    }
    let position = matching.findIndex((entry) => entry.id === ruleId);
    if (position === -1) {
      search.value = '';
      category.value = classification.value = '';
      status.value = 'all';
      calculate();
      position = matching.findIndex((entry) => entry.id === ruleId);
    }
    if (position === -1) return false;
    const nextOffset = Math.floor(position / pageSize) * pageSize;
    const changed = selected !== ruleId || offset !== nextOffset || wasMissing;
    if (changed) {
      offset = nextOffset;
      selected = ruleId;
      renderList();
    }
    workbench.setAttribute('data-detail-active', '');
    rememberFilters();
    if (focus && selectedHeading && (changed || !inspector.contains(document.activeElement))) {
      selectedHeading.focus({ preventScroll: true });
      (narrow.matches ? back : selectedHeading).scrollIntoView({
        block: narrow.matches ? 'start' : 'nearest',
      });
    }
    return true;
  };
}

function decodeHash() {
  const raw = location.hash.slice(1);
  if (raw.startsWith('crawl-url=') || raw.startsWith('site-architecture?')) return raw;
  try {
    return decodeURIComponent(raw);
  } catch {
    return '';
  }
}

function reportSection(hash) {
  if (['', 'report', 'report-overview', 'ask-sonjoo'].includes(hash)) return ['report', ''];
  if (hash === 'fix-queue' || hash === 'fix-queue?all') return ['fix-queue', ''];
  if (hash === 'fix-validation') return ['fix-validation', ''];
  if (hash.startsWith('fix-')) return ['fix-queue', hash.slice(4)];
  if (/^report-findings(\?(status=(fail|warn|issues|not-measured|not-applicable|unknown-applicability)(&category=[a-zA-Z0-9_-]+)?|classification=(issue|warning|opportunity)))?$/.test(hash)) return ['report-findings', ''];
  if (hash.startsWith('finding-')) return ['report-findings', hash.slice(8)];
  if (hash === 'crawl-explorer' || hash.startsWith('crawl-explorer?') || hash.startsWith('crawl-url=')) return ['crawl-explorer', ''];
  if (hash === 'site-architecture' || hash.startsWith('site-architecture?')) return ['site-architecture', ''];
  if (hash === 'search-console') return [hash, ''];
  if (hash === 'audit-comparison' || hash === 'crawl-comparison') return [hash, ''];
  return [null, ''];
}

export async function renderReport(main, route) {
  const { id, retained } = route;
  const base = `/api/${retained ? 'runs' : 'audits'}/${encodeURIComponent(id)}`;
  const loading = el('p', { class: 'route-loading', role: 'status' }, t('Opening report…'));
  main.replaceChildren(loading);
  main.setAttribute('aria-busy', 'true');
  let payload;
  const info = getInfo().catch(() => null);
  try {
    payload = await api(retained ? base + '/result' : base);
  } catch (error) {
    main.removeAttribute('aria-busy');
    const missing = error.status === 404;
    const message = missing
      ? retained ? t('Temporary reports expire after 15 minutes or when another audit starts. Open Reports to find saved audits.')
        : t('This report is missing or has been removed from Reports.')
      : (error.message ?? t('The report could not be opened.'));
    const actions = el('div', { class: 'row' },
      link('/history', t('Open saved reports'), 'button primary'),
      missing ? link('/run', t('New audit'), 'button') : button(t('Retry'), () => renderReport(main, route)));
    main.replaceChildren(pageHeader({ title: t('Report unavailable'), description: message, actions }));
    document.title = 'Report unavailable · Sonjoo';
    return;
  }
  const categories = (await info)?.categories ?? [];
  main.removeAttribute('aria-busy');
  const context = {
    ...payload, ...route, base,
    architectureAvailable: payload.result.extras?.crawlIndex?.available === true,
    pdfAvailable: info.then(data => data?.capabilities?.browserRender === true),
    ruleMetadata: payload.ruleMetadata ?? {},
    categoryNames: new Map([
      ...categories.map(({ id, name }) => [id, name]),
      ...(payload.result.categoryResults ?? []).filter(({ categoryName }) => categoryName)
        .map(({ categoryId, categoryName }) => [categoryId, categoryName]),
    ]),
    evidenceCategories: new Set((payload.result.reportSummary?.focusAreas ?? [])
      .filter(({ state }) => state === 'evidence-only').map(({ categoryId }) => categoryId)),
    justCompleted: consumeCompletion(),
  };
  const page = el('div', { class: 'report-page', id: 'report' });
  const validation = context.result.extras?.fixValidation;
  const titleAddress = context.result.url ?? context.audit?.startUrl;
  const site = context.audit?.domain || (safeAddress(titleAddress) ? new URL(titleAddress).hostname : null);
  restoreSwitchedFilters(site);
  const date = context.audit?.completedAt ?? context.result.timestamp;
  const header = el('header', { class: 'report-header' },
    el('div', { class: 'report-heading' },
      el('div', { class: 'report-identity' }, el('h1', {}, t('Audit report')),
        site ? auditPicker(context, site, date) : date && el('time', { datetime: date }, formatDate(date))),
      titleAddress && el('div', { class: 'report-address', title: titleAddress }, address(titleAddress))),
    reportTools(context, site));
  if (site) {
    const project = document.getElementById('project-link');
    project.href = '/sites?' + new URLSearchParams({ domain: site });
    project.textContent = site;
  }
  const meta = el('div', { class: 'report-record' });
  const state = retained ? context.saveFailed ? t('Automatic save failed') : t('Temporary report')
    : validation ? t('Fix validation') : context.audit?.source === 'schedule' ? t('Scheduled crawl') : t('Saved report');
  meta.append(el('span', { class: 'report-chip', 'data-tone': context.saveFailed ? 'warn' : 'record' }, state));
  const scoringVersion = context.result.run?.scoringVersion ?? context.result.scoringVersion
    ?? context.audit?.run?.scoringVersion ?? context.audit?.scoringVersion;
  const scope = context.result.extras?.crawlIndex?.scope?.mode;
  const crawl = context.result.run?.crawl ?? context.audit?.run?.crawl;
  const scopeName = { sitemap: t('XML sitemap'), linked: t('Website crawl'), list: t('URL list') }[scope]
    ?? (crawl === false ? t('Single page') : crawl ? t('Website crawl') : null);
  if ((context.result.run?.networkProfile ?? context.audit?.run?.networkProfile)?.authenticated) meta.append(el('strong', {}, 'Private · signed-in observations'));
  if (scopeName) meta.append(el('span', {}, scopeName));
  meta.append(el('span', {}, scoringModelLabel(scoringVersion)));
  if (validation && Number.isFinite(context.result.overallScore)) meta.append(el('span', {}, 'Score covers the selected checks.'));
  if (context.result.completionState === 'completed-with-gaps') meta.append(el('span', {
    class: 'report-chip', 'data-tone': 'warn',
  }, t('Completed with gaps')));
  if (retained) meta.append(el('span', {}, context.saveFailed ? 'Retry saving or export a copy.'
    : 'Save to keep this report in your library.'));
  meta.append(el('bdi', { class: 'report-id' }, id));
  page.append(header, meta);
  const reviewRun = context.result.run?.reviewRunId ?? context.audit?.run?.reviewRunId;
  if (reviewRun) page.append(crawlReviewResults(reviewRun));

  const entries = reportEntries(context);
  const categoriesByRule = new Map(entries.map(({ id, categoryName }) => [id, categoryName]));
  const summary = context.result.reportSummary;
  const fixes = (summary?.repairQueue ?? summary?.fixQueue ?? []).map((fix) => ({
    ...fix, categoryName: categoriesByRule.get(fix.ruleId) ?? fix.categoryName,
  }));
  context.estimates = new Map();
  context.citations = () => citations(context.result, entries, fixes, context.estimates);
  context.fixesByRule = new Map(fixes.flatMap(fix => (fix.affectedRuleIds ?? [fix.ruleId]).map(id => [id, fix])));
  const findingRules = new Set(entries.map(({ id: ruleId }) => ruleId));
  context.ruleHref = ({ ruleId }) => context.fixesByRule.has(ruleId) ? fixHash(context.fixesByRule.get(ruleId).ruleId)
    : findingRules.has(ruleId) ? findingHash(ruleId) : null;
  const nav = el('nav', { class: 'context-nav report-nav', 'aria-label': t('Report sections'), 'data-heading': t('Audit report') });
  const body = el('div', { class: 'report-body' });
  const sections = new Map();
  const jump = el('select', { class: 'report-jump', 'aria-label': t('Report section'), onchange: () => {
    location.hash = jump.value;
  } });
  const symbols = { report: 'summary', 'fix-validation': 'check', 'fix-queue': 'issues', 'search-console': 'search',
    'crawl-explorer': 'book', 'site-architecture': 'scope-crawl', 'audit-comparison': 'compare' };
  const tabs = [
    ['report', t('Summary')],
    ['fix-validation', t('Validation'), null, !validation],
    ['fix-queue', t('Issues'), fixes.length],
    ['report-findings', t('All checks')],
    ['crawl-explorer', t('Pages'), null, !context.result.extras?.crawlIndex?.available],
    ['site-architecture', t('Architecture'), null, !context.architectureAvailable],
    ['search-console', t('Search Console')],
    ['audit-comparison', t('Compare'), null, retained],
    ['crawl-comparison', t('Crawl URLs'), null, retained || !context.result.extras?.crawlIndex?.available],
  ];
  for (const [key, title, count, unavailable] of tabs) {
    if (unavailable) continue;
    const anchor = link('#' + key, title);
    anchor.title = title;
    if (symbols[key]) anchor.prepend(icon(symbols[key], 17));
    if (count > 0) anchor.append(el('span', { class: 'report-nav-count', 'aria-hidden': 'true' }, count));
    const host = el('section', { class: 'report-section', id: key === 'report' ? 'report-overview' : key, tabindex: '-1' });
    host.hidden = true;
    sections.set(key, { anchor, host, title });
    if (key !== 'report-findings' && key !== 'crawl-comparison') {
      nav.append(anchor);
      jump.append(el('option', { value: key }, title));
    }
    body.append(host);
  }
  const issueViews = el('nav', { class: 'issue-views', 'aria-label': t('Issue views') },
    link('#fix-queue', priorityTitle(fixes)), sections.get('report-findings').anchor);
  const compareViews = el('nav', { class: 'issue-views', 'aria-label': t('Comparison type') },
    link('#audit-comparison', t('Audits')), sections.get('crawl-comparison')?.anchor);
  document.getElementById('section-nav').replaceChildren(nav);
  const navigationNote = el('p', { role: 'status', class: 'report-snapshot-note', hidden: true });
  page.append(jump, issueViews, compareViews, navigationNote, body);
  main.replaceChildren(page);
  let activeSection;
  let urlOpener;

  async function loadModule(section, key, focus) {
    const { host } = section;
    const titles = { 'crawl-comparison': t('Compare crawl URLs'), 'crawl-explorer': t('Crawl Explorer'), 'site-architecture': t('Site Architecture Explorer'), 'audit-comparison': t('Compare audits') };
    const loading = { 'crawl-comparison': 'Loading comparisons…', 'crawl-explorer': 'Loading crawl inventory…', 'site-architecture': 'Loading site architecture…', 'audit-comparison': 'Loading comparisons…' };
    const pending = el('p', { class: 'route-loading', role: 'status' }, loading[key]);
    host.replaceChildren(pending);
    host.setAttribute('aria-busy', 'true');
    try {
      if (key === 'site-architecture') {
        const { renderArchitecture } = await import('./architecture.js');
        section.openHash = renderArchitecture(host, context);
      } else {
        const module = await import('./investigate.js');
        if (key === 'crawl-explorer') Object.assign(section, module.renderInventory(host, context));
        else await module.renderComparison(host, context, key === 'crawl-comparison');
      }
      if (pending.isConnected) pending.remove();
      if (activeSection === key) {
        const keepFocus = focus && host.contains(document.activeElement);
        const hash = decodeHash();
        if (keepFocus) moveFocus(section, hash);
        else section.openHash?.(hash, false);
      }
    } catch (error) {
      host.replaceChildren(sectionHeading(titles[key]));
      showError(host, error.message || t('This view could not be loaded.'));
      host.append(button(t('Retry'), () => loadModule(section, key, true)));
    } finally {
      host.removeAttribute('aria-busy');
    }
  }

  function show(hash, focus = false) {
    if (!hash && validation) hash = 'fix-validation';
    const [requested, ruleId] = reportSection(hash);
    if (!requested && activeSection) return;
    const key = sections.has(requested) ? requested : 'report';
    navigationNote.hidden = !requested || requested === key;
    if (!navigationNote.hidden) {
      const name = tabs.find(([id]) => id === requested)?.[1] ?? 'That section';
      const reason = requested === 'fix-validation' ? 'a fix validation report'
        : requested === 'audit-comparison' ? 'a saved audit'
        : requested === 'crawl-comparison' ? 'a saved crawl with a URL inventory'
        : 'a crawl with a URL inventory';
      navigationNote.replaceChildren(`The ${name} view requires ${reason}. Summary opened instead. `,
        site ? link('/history?' + new URLSearchParams({ domain: site }), t('Choose another audit'))
          : link('/run', t('Start a new audit')));
      hash = key;
      history.replaceState(null, '', '#' + key);
    }
    page.dataset.section = key;
    const target = sections.get(key);
    const restoreOpener = focus && activeSection === 'crawl-explorer' && urlOpener?.from === hash
      && urlOpener.element.isConnected;
    // Release the inspector’s native focus trap before restoring the originating link.
    if (activeSection !== key) sections.get(activeSection)?.leave?.();
    activeSection = key;
    const origin = urlDetailRoute(hash)?.from;
    const source = origin === 'validation-' + id && validation ? 'fix-validation' : reportSection(origin ?? hash)[0];
    const parent = sections.has(source) ? source : key;
    const sectionLabel = sections.get(parent)?.title ?? target.title;
    jump.value = parent === 'report-findings' ? 'fix-queue' : parent === 'crawl-comparison' ? 'audit-comparison' : parent;
    document.getElementById('topline-route').textContent =
      [sectionLabel, hash.startsWith('crawl-url=') && t('URL details'), date && formatDate(date)].filter(Boolean).join(' / ');
    compareViews.hidden = !sections.has('crawl-comparison') || !['audit-comparison', 'crawl-comparison'].includes(key);
    if (key === 'audit-comparison') compareViews.firstChild.setAttribute('aria-current', 'location');
    else compareViews.firstChild.removeAttribute('aria-current');
    issueViews.hidden = !['fix-queue', 'report-findings'].includes(key);
    if (key === 'fix-queue') issueViews.firstChild.setAttribute('aria-current', 'location');
    else issueViews.firstChild.removeAttribute('aria-current');
    for (const [id, section] of sections) {
      section.host.hidden = id !== key && !(origin && id === parent && section.mounted);
      if (id === parent || id === 'fix-queue' && parent === 'report-findings' || id === 'audit-comparison' && parent === 'crawl-comparison') section.anchor.setAttribute('aria-current', 'location');
      else section.anchor.removeAttribute('aria-current');
    }
    if (!target.mounted) {
      target.mounted = true;
      if (key === 'report') reportSummary(target.host, context, entries, fixes);
      else if (key === 'search-console') {
        target.host.append(el('p', { role: 'status' }, t('Opening Search Console data…')));
        api(base + '/search-console').catch(error => ({ error: error.message })).then(data => {
          target.host.replaceChildren();
          if (!data.performance && !data.inspection && !data.error) {
            target.host.append(emptyState(t('No search data for this audit'), t('Choose Search Console or import Pages.csv when starting a new audit.'), rerunLink(context)));
          } else renderSearchConsole(target.host, data, context);
          if (activeSection === key && document.activeElement === target.host) moveFocus(target, hash);
        });
      }
      else if (key === 'fix-validation') target.openHash = renderFixValidation(target.host, context);
      else if (['fix-queue', 'report-findings'].includes(key)) {
        target.select = issueWorkspace(target.host, context, entries, fixes, key === 'fix-queue', issueViews.firstChild);
      } else {
        loadModule(target, key, focus);
      }
    }
    if (target.select?.(ruleId, focus && !restoreOpener, hash)) {
      if (restoreOpener) {
        urlOpener.element.focus({ preventScroll: true });
        urlOpener.element.scrollIntoView({ block: 'center' });
        urlOpener = undefined;
      }
      return;
    }
    if (restoreOpener && (key === 'site-architecture' || key === 'search-console')) {
      target.openHash?.(hash, false);
      urlOpener.element.focus({ preventScroll: true });
      urlOpener.element.scrollIntoView({ block: 'center' });
      urlOpener = undefined;
      return;
    }
    if (hash === 'ask-sonjoo') {
      const input = document.getElementById('ask-sonjoo');
      input.focus({ preventScroll: true });
      input.scrollIntoView({ block: 'center' });
    } else if (focus) moveFocus(target, hash);
  }

  function moveFocus(section, hash = '') {
    const { host } = section;
    if (section.openHash?.(hash)) return;
    const heading = host.querySelector('h2') ?? host;
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
    window.scrollTo(0, 0);
  }

  document.addEventListener('click', (event) => {
    const anchor = event.target.closest('a[href^="#"]');
    const destination = anchor && urlDetailRoute(anchor.hash);
    if (destination?.from && !event.defaultPrevented && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey
      && ['fix-queue', 'report-findings', 'site-architecture', 'search-console'].includes(activeSection)) {
      urlOpener = { from: destination.from, element: anchor };
    }
    if (anchor?.hash === location.hash && !event.defaultPrevented && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey) {
      show(decodeHash(), true);
    }
  });
  window.addEventListener('hashchange', () => show(decodeHash(), true));
  const initialHash = decodeHash() || (validation ? 'fix-validation' : '');
  show(initialHash, Boolean(initialHash) && Boolean(reportSection(initialHash)[0]));
}
