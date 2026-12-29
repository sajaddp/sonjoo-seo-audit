export const efforts = ['Small', 'Medium', 'Large', 'Unknown'];

export function impact(fix) {
  if (fix.reviewState === 'needs-verification' || !['fail','warn'].includes(fix.status)) return 'Verify first';
  if (fix.priorityReason) return 'Critical';
  const broad = fix.affectedUrls > 1 || fix.targetScope === 'site';
  if (fix.status === 'fail') return broad ? 'High' : 'Moderate';
  return broad ? 'Moderate' : 'Limited';
}

// Describe the recorded scope independently of numeric scoring and CI gates.
export function auditHealth(result, pages, scoredIssues) {
  const evidence = result.scoreReliability;
  const blocked = evidence?.blockedPages ?? 0;
  // Measured and blocked public pages are disjoint populations.
  if (evidence?.entryBlocker || (blocked > 0 && blocked >= evidence.measuredPages))
    return 'Critical';
  if (blocked > 0) return 'Poor';

  const repairs = result.reportSummary?.repairQueue;
  if (!pages || !repairs || !['measured', 'incomplete'].includes(evidence?.state)
      || evidence.restrictedRuleSelection || result.scoreHeadlineAvailable === false
      || result.completionState === 'completed-with-gaps') return 'Insufficient data';

  const confirmed = repairs.filter(fix => impact(fix) !== 'Verify first');
  if (confirmed.some(fix => fix.priorityReason || (fix.status === 'fail'
      && fix.scoringRole === 'measured' && fix.failedPages > 1 && fix.failedPages * 2 >= pages)))
    return 'Poor';
  if (scoredIssues || confirmed.some(fix => fix.status === 'fail' || fix.scoringRole !== 'diagnostic'))
    return 'Needs attention';
  return evidence.state === 'measured' ? 'Healthy' : 'Insufficient data';
}

export function effort(fix, overrides) {
  if (overrides.has(fix.ruleId)) return overrides.get(fix.ruleId);
  if (impact(fix) === 'Verify first') return 'Unknown';
  if (fix.ruleId === 'security-https') return 'Large';
  if (fix.sharedCause || fix.hypothesis || fix.affectedRuleIds?.length > 1) return 'Medium';
  if (fix.affectedUrls === 1 && /^core-(title|description)-/.test(fix.ruleId)) return 'Small';
  return 'Unknown';
}

// Citations keep the scope explicit. Do not interpret arbitrary prose as measured evidence.
export function citations(result, entries, fixes, overrides) {
  const values = new Map();
  const add = (key, value, unit = '') => {
    if (Number.isFinite(value) || (unit === 'effort' && value !== 'Unknown')) values.set(key, { value, unit });
  };
  const measured = result.coverage?.measured ?? result.crawledPages;
  add('pages', measured);
  if (result.coverage?.attempted > 0 && Number.isFinite(result.coverage.measured)) {
    add('coverage', 100 * measured / result.coverage.attempted, '%');
  }
  if (result.categoryResults?.length) {
    add('failed rules', entries.filter(e => e.status === 'fail').length);
    add('warning rules', entries.filter(e => e.status === 'warn').length);
  }
  if (result.page) {
    for (const { id, row } of entries) add(id + ' response', row.details?.responseTimeMs, 'ms');
  }
  for (const fix of fixes) {
    values.set(fix.ruleId, {});
    add(fix.ruleId + ' affected', fix.affectedUrls);
    add(fix.ruleId + ' effort', effort(fix, overrides), 'effort');
  }
  return values;
}

export function citationText(key, { value, unit }) {
  if (value == null) return '[' + key + ']';
  return '[' + key + ': ' + (unit === '%' ? +value.toFixed(2) : value) + (unit === 'effort' ? '' : unit) + ']';
}

export function reviewNarrative(text, values) {
  const issues = [];
  const prose = text.replace(/\[([^\[\]\n]+)\]/g, (passage, body) => {
    const colon = body.indexOf(':');
    const key = (colon === -1 ? body : body.slice(0, colon)).trim();
    const claim = colon === -1 ? '' : body.slice(colon + 1).trim();
    const source = values.get(key);
    const number = claim.match(/^(\d+(?:\.\d+)?)\s*(%|ms|s)?$/);
    if (!source) {
      issues.push([passage, /^[\w-]+$/.test(key) && colon < 0 ? 'Missing action ID' : 'Unverifiable']);
    } else if (source.value == null && colon === -1) {
      return '';
    } else if (source.unit === 'effort' && efforts.includes(claim)) {
      if (source.value !== claim) issues.push([passage, 'Contradiction', citationText(key, source)]);
    } else if (number && (source.unit === (number[2] ?? '') || source.unit === 'ms' && number[2] === 's')) {
      const expected = source.value / (number[2] === 's' ? 1000 : 1);
      const precision = number[1].split('.')[1]?.length ?? 0;
      const tolerance = source.unit ? Math.min(.5 * 10 ** -precision, source.unit === '%' ? .5 : number[2] === 's' ? .05 : .5) : 0;
      if (Math.abs(expected - Number(number[1])) > tolerance + 1e-10)
        issues.push([passage, 'Contradiction', citationText(key, source)]);
    } else issues.push([passage, 'Unverifiable', citationText(key, source)]);
    return '';
  });
  const passages = text.split('\n');
  for (const [index, line] of prose.split('\n').entries()) {
    if (/\p{N}|\[|\]|\b(forecast|predict|will|guarantee)\b/iu.test(line)) issues.push([passages[index].trim(), 'Unverifiable']);
  }
  return issues;
}
