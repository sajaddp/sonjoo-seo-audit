import { t } from '../../../workbench/locale.js';
import { counted } from '../../../workbench/core.js';

export const statusLabels = {
  fail: 'Failed',
  warn: 'Warning',
  pass: 'Passed',
  'not-measured': 'Not measured',
  'not-applicable': 'Not applicable',
  'unknown-applicability': 'Unknown applicability',
  advisory: 'Advisory',
};
export const findingHash = (id) => '#finding-' + encodeURIComponent(id);
export const fixHash = (id) => '#fix-' + encodeURIComponent(id);
export const priorityTitle = fixes => fixes.some(needsReview) ? t('Prioritized issues') : t('Prioritized fixes');
export const needsReview = fix => fix?.reviewState === 'needs-verification';
export const defaultClass = { fail: 'issue', warn: 'warning' };
export function severityBreakdown(row, fix, formatCount = counted) {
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

export function searchable(value) {
  return String(value ?? '').toLocaleLowerCase().replace(/ي/g, 'ی').replace(/ك/g, 'ک')
    .replace(/e[- ]+e[- ]+a[- ]+t/g, 'eeat').trim();
}

// Prefer rule matches over sample URLs shared by many checks.
export function searchRules(rows, value, fixesByRule) {
  const query = searchable(value);
  if (!query) return rows;
  const direct = rows.filter(entry => entry.haystack?.includes(query) || searchable(entry.name).includes(query)
    || needsReview(fixesByRule.get(entry.id)) && 'needs verification'.includes(query));
  return direct.length ? direct : rows.filter(entry => entry.pageText?.includes(query));
}

export function decodeHash() {
  const raw = location.hash.slice(1);
  if (raw.startsWith('crawl-url=') || raw.startsWith('site-architecture?')) return raw;
  try {
    return decodeURIComponent(raw);
  } catch {
    return '';
  }
}

export function reportSection(hash) {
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

// Counts are per rule. Never divide a grouped repair or a destination count by a page count.
export function pageShare(row, fix) {
  if (row.targetScope === 'site' || fix?.targetScope === 'site' || fix?.affectedRuleIds?.length > 1) return null;
  const { affected: affectedPages, measured: measuredPages } = row.pageReach ?? {};
  if (!Number.isSafeInteger(affectedPages) || !Number.isSafeInteger(measuredPages)
      || measuredPages <= 0 || affectedPages < 0 || affectedPages > measuredPages
      || (fix && fix.affectedUrls !== affectedPages)) return null;
  const percent = 100 * affectedPages / measuredPages;
  return percent > 0 && percent < 0.01 ? '<0.01%' : percent < 100 && percent >= 99.995 ? '>99.99%' : Number(percent.toFixed(2)) + '%';
}
