import { formatDate, historyScoreNote, scoringModelLabel } from '../../../workbench/core.js';
import { isolateLtr, t } from '../../../workbench/locale.js';
import { quantity } from './coverage.js';

export const ruleOutcomes = {
  pass: [t('Passed'), 'ok'],
  warn: [t('Warning'), 'warning'],
  fail: [t('Failed'), 'danger'],
  'not-measured': [t('Not measured'), ''],
};

export const crawlFields = {
  title: t('Title'), metaDescription: t('Meta description'), h1: 'First H1', h1Count: 'H1 count',
  depth: 'Scheduling depth', linkDistance: 'Link distance', reachability: 'Reachability', internalOutlinkCount: 'Internal outlinks',
  status: t('HTTP status'),
  finalStatus: 'Final HTTP status',
  finalUrl: 'Final URL',
  canonical: 'Canonical',
  indexability: t('Indexability'),
};

export const items = (value) => Array.isArray(value) ? value : [];

export function focusItem(item, block = 'nearest') {
  if (!item || !item.isConnected || item.closest('[hidden]')) return;
  item.focus({ preventScroll: true });
  item.scrollIntoView({ block, inline: 'nearest' });
}

export function updateFocus(previous, next, block) {
  if ([document.body, previous].includes(document.activeElement)) focusItem(next, block);
}

export function display(value) {
  if (value == null || value === '') return '—';
  if (typeof value !== 'object') return String(value);
  if (Array.isArray(value)) return value.join(', ') || '—';
  return JSON.stringify(value);
}

export function reportOption(report) {
  const date = formatDate(report.startedAt);
  const score = historyScoreNote(report) ?? (Number.isFinite(report.overallScore)
    ? isolateLtr(`${quantity(report.overallScore)}/100`) : t('No score'));
  return [
    date !== '—' ? date : '',
    isolateLtr(report.auditId),
    isolateLtr(report.startUrl ?? report.domain ?? ''),
    score,
    scoringModelLabel(report.scoringVersion ?? report.run?.scoringVersion),
  ].filter(Boolean).join(' · ');
}

const toggles = ['Core Web Vitals', 'sitemap-only scope', 'sitemap discovery', 'JavaScript URL discovery',
  'mobile parity', 'simulated interaction', 'crawl delay override', 'staging mode', 'robots policy',
  'robots crawl delay policy', 'external link checks'];
const units = {
  'request timeout': 'ms', 'crawl time limit': 's', 'crawl request delay': 'ms', 'per-host request delay': 'ms',
  'maximum retry delay': 'ms', 'external link timeout': 'ms', 'external link cache lifetime': 'days',
};
export function measurementValue(setting, value) {
  if (value === 'true' || value === 'false') {
    if (setting === 'crawl mode') return value === 'true' ? t('Website crawl') : t('Single page');
    if (toggles.includes(setting)) return value === 'true' ? t('Enabled') : t('Disabled');
  }
  return Object.hasOwn(units, setting) && /^\d+$/.test(value) ? `${value} ${units[setting]}` : display(value);
}
