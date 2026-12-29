import { t } from '../../../workbench/locale.js';

export const colorModes = {
  status: t('Page status'),
  index: t('Indexability'),
  http: t('HTTP status'),
  depth: t('Recorded crawl depth'),
  score: t('Internal link score / 100'),
};

const unknown = [t('Unknown'), '#777e87'];
const mixed = [t('Mixed'), '#8658b8'];
const blue = '#3674bd', teal = '#168675', orange = '#b76b19', red = '#cc414a';
const bands = {
  index: [[t('Indexable'), teal], [t('Non-indexable'), red], [t('Blocked by robots.txt'), orange], [t('Review indexing'), blue]],
  http: [['1xx', '#6384a8'], ['2xx', teal], ['3xx', blue], ['4xx', orange], ['5xx', red]],
  depth: [['0', teal], ['1–3', blue], ['4–6', orange], ['7+', red]],
  score: [['0–<25', red], ['25–<50', orange], ['50–<75', blue], ['75–100', teal]],
};

export function band(mode, node) {
  const values = bands[mode];
  const status = node.status ?? node.finalStatus;
  if (mode === 'index') {
    if (node.indexability === 'indexable') return values[0];
    if (node.indexability === 'robots-blocked') return values[2];
    if (['canonical-elsewhere', 'non-html'].includes(node.indexability)) return values[3];
    if (['noindex', 'redirect', 'redirect-loop'].includes(node.indexability)
      || (node.indexability === 'http-status' && Number.isInteger(status) && status >= 300 && status < 600)) return values[1];
  } else if (mode === 'http') {
    if (Number.isInteger(status)) return values[Math.floor(status / 100) - 1] ?? unknown;
  } else if (mode === 'depth') {
    const depth = Object.hasOwn(node, 'crawlDepth') ? node.crawlDepth : node.depth;
    if (Number.isInteger(depth) && depth >= 0) return values[depth === 0 ? 0 : depth <= 3 ? 1 : depth <= 6 ? 2 : 3];
  } else if (mode === 'score') {
    const score = node.linkScore;
    if (Number.isFinite(score) && score >= 0 && score <= 100) return values[Math.min(3, Math.floor(score / 25))];
  } else return null;
  return unknown;
}

export function legend(mode, circular) {
  return bands[mode] ? [...bands[mode], unknown, ...(circular ? [mixed] : [])] : [];
}

export function branchBand(mode, part, byUrl) {
  const colors = new Set(part.urls.map(url => band(mode, byUrl.get(url))));
  return colors.size > 1 ? mixed : colors.values().next().value;
}
