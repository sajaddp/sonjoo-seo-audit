import { language, t } from './locale.js';
import { statusClasses, indexabilityNames } from './core.js';
import { extractionStatus } from './extraction-results.js';

export const discoveryNames = {
  entry: 'Starting URL',
  gsc: 'Search Console',
  ga4: 'GA4',
  link: 'Internal link',
  sitemap: t('Sitemap'),
  javascript: 'JavaScript link',
  import: t('URL list'),
  redirect: t('Redirect'),
  canonical: 'Canonical declaration',
};
export const discoveryMeasurements = {
  measured: t('Measured'),
  'not-fetched': t('Not fetched'),
  'fetch-failed': 'Fetch failed',
  'redirect-policy-blocked': 'Redirect destination blocked by crawl policy',
  'depth-limit': 'Beyond the crawl depth limit',
  filtered: 'Excluded by crawl URL filters',
  'robots-blocked': 'Blocked by robots.txt',
  nofollow: 'Only discovered through nofollow links',
};
export const canonicalStates = { self: 'Self-referencing', other: 'Points elsewhere', missing: 'Missing', unmeasured: t('Unmeasured') };
export const metadataStates = { present: 'Present', missing: 'Missing', unmeasured: t('Unmeasured') };
export const pageSizes = [25, 50, 100];
export const pageSizeKey = 'sonjoo.inventory.page-size';

export const preferenceKey = 'sonjoo-inventory-columns-v1';
export const maximumWidth = 720;
const integers = new Intl.NumberFormat(language);
const decimals = new Intl.NumberFormat(language, { maximumFractionDigits: 3 });

export const columns = [
  { key: 'url', label: t('URL'), width: 420, min: 120, essential: true },
  { key: 'status', label: t('HTTP'), width: 112, min: 64, mobile: 66, essential: true },
  { key: 'indexability', label: t('Indexability'), width: 156, min: 94, mobile: 100, essential: true },
  { key: 'title', label: t('Page title'), width: 380, min: 140, essential: true },
  { key: 'metaDescription', label: t('Meta description'), width: 320 },
  { key: 'h1', label: t('First H1'), width: 280 },
  { key: 'h1Count', label: t('H1 count'), width: 112, unit: 'count' },
  { key: 'wordCount', label: t('Word count'), width: 130, unit: 'count' },
  { key: 'canonical', label: t('Canonical URL'), width: 280, address: true },
  { key: 'canonicalState', label: t('Canonical state'), width: 156 },
  { key: 'robotsDirectives', label: t('Robots directives'), width: 185 },
  { key: 'finalUrl', label: t('Final URL'), width: 280, address: true },
  { key: 'finalStatus', label: t('Final HTTP'), width: 115, unit: 'count' },
  { key: 'redirectCount', label: t('Redirects'), width: 116, unit: 'count' },
  { key: 'contentType', label: t('Content type'), width: 174 },
  { key: 'responseTimeMs', label: t('Response time'), width: 140, unit: 'ms' },
  { key: 'sources', label: t('Discovery source'), width: 190 },
  { key: 'measurement', label: t('Discovery measurement'), width: 215 },
  { key: 'depth', label: t('Crawl scheduling depth'), width: 162, unit: 'count' },
  { key: 'inlinkCount', label: t('Inlinks'), width: 100, unit: 'count' },
  { key: 'internalOutlinkCount', label: t('Internal outlinks'), width: 148, unit: 'count' },
  { key: 'externalOutlinkCount', label: t('External outlinks'), width: 148, unit: 'count' },
  { key: 'rendered', label: t('Rendered HTML'), width: 152 },
  { key: 'lcpMs', label: t('LCP'), width: 105, unit: 'ms' },
  { key: 'cls', label: t('CLS'), width: 93, unit: 'decimal' },
  { key: 'inpMs', label: t('INP'), width: 105, unit: 'ms' },
  { key: 'customExtraction', label: t('Custom extraction'), width: 330 },
];

export const inventoryKeys = columns.map(column => column.key);

const defaultKeys = columns.filter((column) => column.essential).map((column) => column.key);
const defaultTotalWidth = columns.reduce((width, column) => width + (column.essential ? column.width : 0), 0);
export const minWidth = (column) => column.min ?? 84;
export const clampWidth = (value, column) => Math.round(Math.max(minWidth(column), Math.min(maximumWidth, value)));

export function readPreferences(snapshot) {
  const defaults = { visible: [...defaultKeys], widths: {} };
  try {
    const saved = snapshot ?? JSON.parse(localStorage.getItem(preferenceKey));
    if (!Array.isArray(saved?.visible)) return defaults;
    return {
      visible: columns.filter(({ key }) => key === 'url' || saved.visible.includes(key)).map(({ key }) => key),
      widths: Object.fromEntries(columns.flatMap((column) => {
        const width = saved.widths?.[column.key];
        return Number.isFinite(width) ? [[column.key, clampWidth(width, column)]] : [];
      })),
    };
  } catch {
    return defaults;
  }
}


export function widthFor(column, viewportWidth, narrow, widths) {
  if (widths[column.key] != null) return widths[column.key];
  if (!narrow) {
    // Keep short headers legible on a narrow inventory.
    if (viewportWidth && viewportWidth < 860 && column.mobile) return column.width;
    return column.essential && viewportWidth
      ? clampWidth(Math.floor(column.width * viewportWidth / defaultTotalWidth), column)
      : column.width;
  }
  if (column.key === 'url') return Math.max(122, Math.min(290, viewportWidth ? viewportWidth - 166 : window.innerWidth - 200));
  return column.mobile ?? column.width;

}

export function previewValue(row, { key, unit }) {
  const value = row[key];
  if (key === 'sources') return row.sources?.map(source => discoveryNames[source] ?? source).join(', ') || null;
  if (key === 'measurement') return discoveryMeasurements[value] ?? value;
  if (key === 'canonical') return row.canonicalState === 'missing' ? '' : value;
  if (key === 'canonicalState') return ({ self: t('Self-referencing'), other: t('Different URL'), missing: '' })[value] ?? null;
  if (key === 'robotsDirectives') return Array.isArray(value) ? value.join(', ') || t('None') : null;
  if (key === 'rendered') return typeof value === 'boolean' ? value ? t('Available') : t('Unavailable') : null;
  if (!unit) return value;
  if (!Number.isFinite(value)) return null;
  if (unit === 'ms') return integers.format(value) + ' ms';
  return (unit === 'decimal' ? decimals : integers).format(value);
}

export function extractionPreview(entry) {
  const matches = entry.matches > 1 ? ' (' + integers.format(entry.matches) + ' ' + t('matches') + ')' : '';
  const limited = entry.truncated ? ' · ' + t('Limited') : '';
  const recorded = entry.preview === '' ? t('(empty value)') : entry.preview ?? t(extractionStatus(entry.status));
  return entry.name + ': ' + recorded + matches + limited;
}

export function urlOrigin(value) {
  try {
    const { origin } = new URL(value);
    if (value.startsWith(origin + '/')) return origin;
  } catch { /* Keep the recorded text for addresses the browser cannot parse. */ }
}

const select = (name, id, first, choices) => ({ name, id, first, choices });
const source = select('source', 'crawl-source', 'All sources', discoveryNames);
const index = select('indexability', 'crawl-indexability', 'All outcomes', indexabilityNames);
const status = { id: 'crawl-http-status', name: 'status', type: 'text', inputmode: 'numeric',
  pattern: '[1-5][0-9]{2}', maxlength: 3, placeholder: 'e.g. 404' };
const textFilter = (name, id, placeholder) => ({ name, id, type: 'search', maxlength: 200, placeholder });
const numberFilter = (name, id) => ({ name, id, type: 'number', min: 0, max: 10000, step: 1 });
export const groups = {
  'Response and indexing': [
    [t('Indexability'), index], ['HTTP status class', select('statusClass', 'crawl-status-class', 'All status classes', statusClasses)],
    [t('HTTP status'), status], ['Content type contains', textFilter('contentType', 'crawl-content-type', 'e.g. text/html')],
  ],
  'URLs and extraction': [
    ['Path contains', textFilter('path', 'crawl-path', 'e.g. /products')],
    ['URL regular expression', textFilter('urlRegex', 'crawl-url-regex', '/products/[0-9]+')],
    ['Extraction name', textFilter('extractionName', 'crawl-extraction-name', 'Color')],
    ['Exact extraction value', textFilter('extractionValue', 'crawl-extraction-value', 'Blue')],
  ],
  'Page metadata': [
    ['Canonical contains', textFilter('canonical', 'crawl-canonical', 'e.g. example.com')],
    ['Canonical state', select('canonicalState', 'crawl-canonical-state', 'Any state', canonicalStates)],
    [t('Title'), select('titleState', 'crawl-title-state', 'Any state', metadataStates)],
    [t('Meta description'), select('descriptionState', 'crawl-description-state', 'Any state', metadataStates)],
    ['H1', select('h1State', 'crawl-h1-state', 'Any state', metadataStates)],
  ],
  'Discovery and links': [
    ['Discovery source', source],
    ['Discovery measurement', select('measurement', 'crawl-measurement', 'Any outcome', {
      ...discoveryMeasurements, unmeasured: t('Unmeasured'),
    })],
    ['Max. scheduling depth', numberFilter('maxDepth', 'crawl-max-depth')],
    ['Min. inlinking pages', numberFilter('minInlinks', 'crawl-min-inlinks')],
  ],
};
export const advanced = Object.values(groups).flat();

export const allowed = new Set(['q', 'sort', 'order', 'orphans', ...advanced.map(([, control]) => control.name)]);

// Only bounded numbers and closed enumerations can be shared. Free text stays local.
const options = new Map(advanced.filter(([, c]) => c.choices).map(([, c]) => [c.name, Object.keys(c.choices)]));
options.set('sort', inventoryKeys);
options.set('order', ['asc', 'desc']);
options.set('orphans', ['true']);
export const shareable = (key, value) => options.get(key)?.includes(value) ||
  (key === 'status' && /^[1-5]\d{2}$/.test(value)) ||
  (['maxDepth', 'minInlinks'].includes(key) && /^\d{1,5}$/.test(value) && Number(value) <= 10000);

const tags = {
  q: (value) => `Search “${value}”`,
  path: (value) => `Path contains ${value}`,
  status: (value) => `HTTP ${value}`,
  statusClass: (value) => statusClasses[value],
  indexability: (value) => indexabilityNames[value] ?? value,
  source: (value) => discoveryNames[value] ?? value,
  canonical: (value) => `Canonical contains ${value}`,
  canonicalState: (value) => `Canonical · ${canonicalStates[value]}`,
  titleState: (value) => `Title · ${metadataStates[value]}`,
  descriptionState: (value) => `Meta description · ${metadataStates[value]}`,
  h1State: (value) => `H1 · ${metadataStates[value]}`,
  measurement: (value) => discoveryMeasurements[value] ?? t('Unmeasured'),
  contentType: (value) => `Content type contains ${value}`,
  maxDepth: (value) => `Crawl scheduling depth ≤ ${value}`,
  minInlinks: (value) => `Inlinking pages ≥ ${value}`,
  urlRegex: (value) => 'URL regex · ' + value,
  extractionName: (value) => 'Extraction · ' + value,
  extractionValue: (value) => 'Value · ' + value,
  orphans: () => 'Orphan candidates',
};

export function filterTags(query) {
  return [...query].filter(([key]) => Object.hasOwn(tags, key)).map(([key, value]) => [key, tags[key](value)]);
}
