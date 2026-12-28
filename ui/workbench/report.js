import { brokenTargets } from '../studio/src/report/evidence.js';
import Issues from '../studio/src/report/Issues.svelte';
import { statusLabels, findingHash, fixHash, priorityTitle, needsReview, defaultClass, severityBreakdown, searchable, decodeHash, reportSection } from '../studio/src/report/rules.js';
import Header from '../studio/src/report/Header.svelte';
import Navigation from '../studio/src/report/Navigation.svelte';
import { SvelteMap } from 'svelte/reactivity';
import { mount } from 'svelte';
import Summary from '../studio/src/report/Summary.svelte';
import { language, t } from './locale.js';
import { citations } from './planning.js';
import { renderSearchConsole } from './search-console.js';
import { api, affectedReach, classificationLabels, counted, destinationCounts, statusClasses, indexabilityNames, sharedTarget, conservativeScoreBounds, el, emptyState, formatDate, getInfo, issueAction, issueAdvice, pageHeader, provisionalScore, repairName, safeAddress, scoreHeadlineWithheld, urlDetailRoute } from './core.js';
import Validation from '../studio/src/explorer/Validation.svelte';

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
const architectureIssues = {
  'links-broken-internal': 'broken',
  'crawl-sitemap-orphan-urls': 'orphan',
  'links-depth': 'deep',
};
const priorityLabels = { high: t('Higher priority'), low: t('Lower priority') };
const countFormat = new Intl.NumberFormat(language);
function sectionHeading(title, caption) {
  const wrapper = el('header', { class: 'report-section-heading' }, el('h2', { tabindex: '-1' }, title));
  if (caption) wrapper.append(el('p', {}, caption));
  return wrapper;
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
  return '/run?' + query;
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

function recordedOutcomeCount(result, role, status) {
  const categories = (result.categoryResults ?? []).filter((category) => category.outcomes);
  if (!categories.length) return null;
  return categories.reduce((total, category) => total + (category.outcomes[role]?.[status] ?? 0), 0);
}

function inventoryBreakdown(coverage, key, labels) {
  const values = coverage?.[key];
  if (!values || Object.entries(values).some(([id, count]) =>
    !Object.hasOwn(labels, id) || !Number.isSafeInteger(count) || count < 0)) return null;
  const buckets = Object.entries(labels).filter(([id]) => values[id] > 0);
  if (!buckets.length) return null;
  const total = buckets.reduce((sum, [id]) => sum + values[id], 0);
  return { key, values, buckets, total };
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
  const caption = rows.length > 5
    ? t('Top 5 of {count} with issues', { count: countFormat.format(rows.length) }) : t('Categories with issues');
  return { scale, caption, rows: rows.slice(0, 5) };
}

function reportPriorities(entries, fixes) {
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
  return { heading: first.some(needsReview) ? t('Start here') : t('Start with these fixes'), rows };
}

// Search only evidence loaded for this audit. No provider, network request or saved prompt.
function askReport(entries, fixes) {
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
  return answer;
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
  const overview = { score: measured ? score : lowerScore ?? null, minimum: lowerScore != null, insufficient, metrics };
  const browser = result.coverage?.browser;
  const inventory = context.architectureAvailable && result.extras.crawlIndex.coverage;
  const broken = entries.some(entry => entry.id === 'links-broken-internal' && entry.status === 'fail');
  const issues = categoryIssues(entries);
  const classes = entries.some(entry => entry.classification) ? Object.entries(classificationLabels).map(([value, name]) => {
    const count = entries.filter(entry => entry.classification === value).length;
    const label = countFormat.format(count);
    return [name, label, count ? { href: '#report-findings?classification=' + value, label: name + ' · ' + label } : null];
  }) : null;
  const breakdown = role => [counted(recordedOutcomeCount(result, role, 'fail'), 'failure'),
    counted(recordedOutcomeCount(result, role, 'warn'), 'warning')].join(' · ');
  const outcomes = failures == null || warnings == null ? null
    : [[t('Scored checks'), breakdown('measured')], [t('Diagnostic checks'), breakdown('diagnostic')]];
  const explain = (result.run?.scoringVersion ?? result.scoringVersion) >= 11;
  const focus = (result.reportSummary?.focusAreas ?? []).map((area) => {
    const name = t(area.name);
    if (Number.isFinite(area.score)) {
      const label = area.state === 'incomplete' ? ' (provisional)' : '';
      return [name, `${area.score}/100${label}`];
    }
    if (area.state === 'not-selected') return [name, t('Not selected')];
    if (area.state === 'not-applicable') return [name, t('Not applicable')];
    if (area.state !== 'evidence-only') return [name, t('Not measured')];
    const finding = entries.find((entry) => entry.categoryId === area.categoryId);
    return [name, t('Evidence only'), finding && {
      href: findingHash(finding.id), label: `Evidence only. Review ${area.name} findings`,
    }];
  });
  const severity = issues || classes || outcomes || focus.length
    ? { categories: issues, classes, outcomes, explain, focus } : null;

  let scoreCoverage;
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
    scoreCoverage = {
      qualifier, limited: reliability.crawlScopeLimited === true, categories: categoryCoverage,
      facts: [
        [t('Pages measured for scoring'), reliability.measuredPages],
        [t('Pages with verified eligibility blockers'), reliability.blockedPages],
        [t('Pages missing required measurements'), reliability.unmeasuredPages],
        [t('Pages with unknown applicability'), reliability.unknownApplicabilityPages],
        [t('Pages outside scoring scope'), reliability.notApplicablePages],
        [t('Measured category weight'), reliability.measuredCategoryWeight],
        [t('Applicable category weight'), reliability.applicableCategoryWeight],
        [t('Nominal category weight'), reliability.nominalCategoryWeight],
        [t('Provisional measured subset'), provisional && Number.isFinite(score) ? `${score} / 100` : null],
      ],
    };
  }
  const caps = (result.scoreCap ?? result.extras?.scoreCap)?.caps ?? [];
  const waived = (result.waivedCaps ?? result.extras?.waivedCaps ?? [])
    .map(entry => typeof entry === 'string' ? entry : entry.reason ?? entry.id).filter(Boolean);
  const coverage = result.ruleCoverage || scoreCoverage || caps.length || waived.length
    ? { coverage: result.ruleCoverage, score: scoreCoverage, caps, waived, reasons } : null;

  const scope = result.extras?.crawlIndex?.scope?.mode;
  const run = { ...audit?.run, ...result.run };
  const rendering = run.renderingProfile;
  const categories = (run.categories ?? []).map((id) => context.categoryNames.get(id) ?? id).join(', ');
  const setup = [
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
  ].filter(([, value]) => value != null && value !== '');
  const policy = run.effectiveConfig;
  let settings;
  if (policy?.ci) {
    const rules = policy.rules ?? {};
    settings = [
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
    ];
  }
  const widgets = {
    score: [t('Score and totals'), overview],
    repairs: [t('Repair priorities'), reportPriorities(entries, fixes)],
    http: [t('HTTP status'), inventoryBreakdown(inventory, 'statusClass', statusClasses)],
    indexability: [t('Indexability'), inventoryBreakdown(inventory, 'indexability', indexabilityNames)],
    severity: [t('Issue severity and focus areas'), severity],
    coverage: [t('Rule coverage'), coverage],
  };
  const offer = context.justCompleted && !context.saveFailed && !status && !result.extras?.fixValidation
      && !browser?.notice && (measured || lowerScore != null) && Number.isSafeInteger(pages) && pages > 0;
  mount(Summary, { target: host, props: {
    widgets, pages, attempted, result, bounds, lowerScore, count, status, offer, broken, answer: askReport(entries, fixes),
    context, setup, settings, scope,
  } });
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

function describe(context, entry, fix, fixQueue) {
  // Aggregates can retain a different page than the prioritized example.
  const example = needsReview(fix) || fix?.priorityReason ? fix.evidencePageUrl : null;
  const row = example && example !== entry.row.details?.pageUrl
    ? { ...entry.row, details: null, message: fix.evidence, reason: null } : entry.row;
  const reach = fix ?? context.fixesByRule.get(entry.id) ?? row;
  const distribution = reach.targetScope === 'site' ? null : severityBreakdown(row, fix);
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
  const metadata = (evidenceOnly ? [[t('Pages with observations'), row.measuredPages]] : scoreMetadata)
    .filter(([, value]) => value != null && value !== '');
  const explanation = {
      fail: t('This check failed. Review the page evidence and affected URLs before making changes.'),
      warn: t('Review this warning against the purpose of the page.'),
      pass: t('The recorded evidence meets the criteria for this check.'),
      advisory: t('This observation alone does not confirm an error.'),
      'not-measured': t('There is insufficient evidence to assess this check.'),
    }[entry.status];
  return { row, distribution, metadata, destinations, recommendation, examplePage, message, evidenceOnly, architectureFilter, explanation };
}

const evidence = { describe, scoringRoleLabels, priorityLabels, findingMessage, ruleStatus, reasons };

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
  mount(Header, { target: page, props: {
    context, site, date, titleAddress, rerun: rerunLink(context),
    section: () => reportSection(decodeHash())[0],
    remember(event, section) {
      if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      const filters = switchedFilters(section);
      try {
        if (filters) sessionStorage.setItem(switchKey, JSON.stringify({ site, href: event.currentTarget.href, filters }));
      } catch { /* The link still works when tab storage is disabled. */ }
    },
  } });
  if (site) {
    const project = document.getElementById('project-link');
    project.href = '/sites?' + new URLSearchParams({ domain: site });
    project.textContent = site;
  }
  const entries = reportEntries(context);
  const categoriesByRule = new Map(entries.map(({ id, categoryName }) => [id, categoryName]));
  const summary = context.result.reportSummary;
  const fixes = (summary?.repairQueue ?? summary?.fixQueue ?? []).map((fix) => ({
    ...fix, categoryName: categoriesByRule.get(fix.ruleId) ?? fix.categoryName,
  }));
  context.estimates = new SvelteMap();
  context.citations = () => citations(context.result, entries, fixes, context.estimates);
  context.fixesByRule = new Map(fixes.flatMap(fix => (fix.affectedRuleIds ?? [fix.ruleId]).map(id => [id, fix])));
  const findingRules = new Set(entries.map(({ id: ruleId }) => ruleId));
  context.ruleHref = ({ ruleId }) => context.fixesByRule.has(ruleId) ? fixHash(context.fixesByRule.get(ruleId).ruleId)
    : findingRules.has(ruleId) ? findingHash(ruleId) : null;
  const body = el('div', { class: 'report-body' });
  const sections = new Map();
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
  for (const [key, title, , unavailable] of tabs) {
    if (unavailable) continue;
    const host = el('section', { class: 'report-section', id: key === 'report' ? 'report-overview' : key, tabindex: '-1' });
    host.hidden = true;
    sections.set(key, { host, title });
    body.append(host);
  }
  const sidebar = mount(Navigation, { target: document.getElementById('section-nav'), props: { tabs, sidebar: true } });
  const navigation = mount(Navigation, { target: page, props: { tabs, priority: priorityTitle(fixes) } });
  const navigationNote = el('p', { role: 'status', class: 'report-snapshot-note', hidden: true });
  page.append(navigationNote, body);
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
    sidebar.activate(key, parent);
    navigation.activate(key, parent);
    document.getElementById('topline-route').textContent =
      [sectionLabel, hash.startsWith('crawl-url=') && t('URL details'), date && formatDate(date)].filter(Boolean).join(' / ');
    for (const [id, section] of sections) {
      section.host.hidden = id !== key && !(origin && id === parent && section.mounted);
    }
    if (!target.mounted) {
      target.mounted = true;
      if (key === 'report') reportSummary(target.host, context, entries, fixes);
      else if (key === 'search-console') {
        target.host.append(el('p', { role: 'status' }, t('Opening Search Console data…')));
        api(base + '/search-console').catch(error => ({ error: error.message })).then(data => {
          target.host.replaceChildren();
          if (!data.performance && !data.inspection && !data.error) {
            target.host.append(emptyState(t('No search data for this audit'), t('Choose Search Console or import Pages.csv when starting a new audit.'), link(rerunLink(context), t('Audit again'), 'button')));
          } else renderSearchConsole(target.host, data, context);
          if (activeSection === key && document.activeElement === target.host) moveFocus(target, hash);
        });
      }
      else if (key === 'fix-validation') target.openHash = mount(Validation, { target: target.host, props: { context } }).openHash;
      else if (['fix-queue', 'report-findings'].includes(key)) {
        target.select = mount(Issues, { target: target.host, props: {
          context, entries, fixes, fixQueue: key === 'fix-queue', linkFix: navigation.linkFix, evidence,
        } }).select;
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
    if (!anchor || event.defaultPrevented || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    const destination = urlDetailRoute(anchor.hash);
    if (destination?.from && ['fix-queue', 'report-findings', 'site-architecture', 'search-console'].includes(activeSection)) {
      urlOpener = { from: destination.from, element: anchor };
    }
    // Return focus in the same interaction, before the browser schedules hashchange.
    if (anchor.id === 'crawl-return' && urlOpener?.from === anchor.hash.slice(1) && urlOpener.element.isConnected) {
      sections.get('crawl-explorer').leave();
      urlOpener.element.focus({ preventScroll: true });
    }
    if (anchor.hash === location.hash) {
      show(decodeHash(), true);
    }
  });
  window.addEventListener('hashchange', () => show(decodeHash(), true));
  const initialHash = decodeHash() || (validation ? 'fix-validation' : '');
  show(initialHash, Boolean(initialHash) && Boolean(reportSection(initialHash)[0]));
}
