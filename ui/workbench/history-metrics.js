import { t } from './locale.js';
import { inventoryBreakdown, statusClasses, indexabilityNames, provisionalScore, scoreHeadlineWithheld } from './core.js';

export function recorded({ result, audit = {}, id }) {
  const run = { ...audit.run, ...result.run };
  const scope =
    result.extras?.crawlIndex?.scope?.mode ?? (run.crawl === false ? 'single' : run.crawl ? 'linked' : 'unknown');
  const rendering = run.renderingProfile
    ? 'custom'
    : run.measureCwv === true
      ? 'browser'
      : run.measureCwv === false
        ? 'HTTP'
        : 'unknown';
  const version = run.scoringVersion ?? result.scoringVersion ?? audit.scoringVersion;
  const pages = result.coverage?.measured ?? result.crawledPages ?? audit.pagesAudited;
  const partial =
    result.completionState === 'completed-with-gaps' ||
    !!result.extras?.fixValidation ||
    audit.source === 'validation' ||
    (audit.status && audit.status !== 'completed');
  const rules = new Map();
  for (const cat of result.categoryResults ?? [])
    for (const row of cat.results ?? []) {
      const single = pages === 1 && !row.notMeasured && ['fail', 'warn', 'pass'].includes(row.status);
      const measured = row.measuredPages ?? (single ? 1 : null);
      const affected =
        measured && !row.notMeasured && row.status !== 'not-measured'
          ? (row.affectedPages ?? (row.status === 'pass' ? 0 : single ? 1 : null))
          : null;
      rules.set(row.ruleId, {
        measured,
        affected,
        category: cat.categoryName || cat.categoryId,
        name: row.ruleName || row.ruleId,
        version: row.ruleVersion ?? audit.engineVersion,
        role: row.scoringRole,
      });
    }
  const score = partial || provisionalScore(result) || scoreHeadlineWithheld(result) ? null : result.overallScore;
  return {
    id: audit.auditId ?? id,
    domain: audit.domain ?? new URL(result.url).hostname,
    date: audit.completedAt ?? result.timestamp,
    start: audit.startUrl ?? result.url,
    limited: audit.scoreScopeComparable === false || result.scoreReliability?.crawlScopeLimited === true,
    method: audit.scoringMethod ?? result.scoringMethod,
    version,
    scope,
    rendering,
    pages,
    rules,
    score,
    partial,
    config: JSON.stringify([
      run.sitemapOnly,
      run.seedUrls,
      run.maxPages,
      run.maxDepth,
      run.categories,
      run.renderingProfile,
      run.mobile,
      run.mobile && run.crawl ? run.mobileBudget ?? 25 : null,
      run.simulateInteraction,
      run.enableRules,
      run.disableRules,
      run.ruleOverrides,
      run.crawlFilters,
      run.discoverSitemaps,
      run.discoverJavascript,
      run.evidenceScope,
    ]),
  };
}

export function difference(a, b, key) {
  if (a.unavailable || b.unavailable) return t('Report unavailable');
  if (a.partial || b.partial) return 'Incomplete or targeted';
  if (a.limited || b.limited) return 'Limited or incomparable scope';
  if (
    a.method !== b.method ||
    !a.version ||
    a.version !== b.version ||
    (key && (!a.rules.get(key)?.version || a.rules.get(key)?.version !== b.rules.get(key)?.version))
  )
    return 'Version differs or unknown';
  if (
    a.scope === 'unknown' ||
    a.rendering === 'unknown' ||
    a.scope !== b.scope ||
    a.rendering !== b.rendering ||
    a.config !== b.config ||
    (key && a.rules.get(key)?.role !== b.rules.get(key)?.role)
  )
    return 'Scope or measurement differs';
  if (!a.pages || a.pages !== b.pages || (key && a.rules.get(key)?.measured !== b.rules.get(key)?.measured))
    return 'Coverage differs';
  return '';
}

export function historyDifference(a, b, key) {
  if (a.unavailable || b.unavailable) return t('Report unavailable');
  if (!a.start || a.start !== b.start) return 'Different or unknown starting URL';
  return difference(a, b, key);
}

// Buckets absent from a recorded distribution are zero. An absent distribution
// is a gap and must not connect the observations on either side.
export function metricSeries(history, metric) {
  let previous = null;
  return history.map(row => {
    let value = row.checked, total = row.attempted;
    if (metric !== 'checked') {
      const http = metric === 'http';
      const distribution = http ? inventoryBreakdown(row, 'statusClass', statusClasses)
        : inventoryBreakdown(row, 'indexability', indexabilityNames);
      const buckets = distribution?.values;
      total = distribution ? distribution.total - (http ? buckets.none ?? 0 : 0) : null;
      value = !total ? null : http ? (buckets['4xx'] ?? 0) + (buckets['5xx'] ?? 0) : buckets.indexable ?? 0;
    }
    const valid = Number.isSafeInteger(value) && value >= 0;
    if (!Number.isSafeInteger(total) || total <= 0 || total < value) total = null;
    const observed = valid && total != null && row.state === 'observed' && Number.isFinite(Date.parse(row.date));
    const delta = observed && previous != null ? value - previous : null;
    previous = observed ? value : null;
    return { ...row, value: valid ? value : null, total, observed, delta };
  });
}
