import { t } from './locale.js';
import { api } from './core.js';

const unknown = 'Unmeasured';
export const depthMeasures = mode => ['Recorded crawl depth', 'Shortest observed link distance'].map((label, index) => ({
  label,
  order: [...Array.from({ length: 10 }, (_, n) => String(n)), '10+'],
  read(row) {
    const value = index ? row.linkDistance : Object.hasOwn(row, 'crawlDepth') ? row.crawlDepth : row.depth;
    if (Number.isSafeInteger(value) && value >= 0) return { value, band: value >= 10 ? '10+' : String(value) };
    const disconnected = index && mode === 'linked' && ['orphan-candidate', 'unreachable-linked'].includes(row.reachability);
    return { band: disconnected ? 'No observed path' : unknown };
  },
}));

function languages(tags, region = false, html = false) {
  if (!tags) return [unknown];
  if (!tags.length) return ['Absent'];
  return [...new Set(tags.map(tag => {
    if (tag.toLowerCase() === 'x-default') return html ? 'Invalid' : 'x-default';
    try {
      const locale = new Intl.Locale(tag);
      return region ? locale.region || 'No region' : locale.baseName;
    } catch { return 'Invalid'; }
  }))];
}
function band(n, thresholds) {
  if (!Number.isFinite(n)) return unknown;
  const i = thresholds.findIndex(cut => n < cut);
  return i < 0 ? thresholds.at(-1)+'+' : i ? thresholds[i-1]+'–<'+thresholds[i] : '<'+thresholds[0];
}
function lengthGroup(n, count, thresholds) {
  if (count === 0) return 'Absent';
  if (count > 1) return 'Multiple';
  if (n === 0) return 'Empty';
  return band(n,thresholds);
}
export const domMetrics = ['Robots meta','Canonical','Title','Description','Internal links','External links'].map(s=>'Rendered · '+s);
export const comparisonState = r => r.comparison?.state ?? unknown;
export const canonicalGroups = 'Duplicate groups · canonical consistency';
export const groupMembers = 'Duplicate group members';
export const canonicalAdvice = {
  'Conflicting declarations': t('Check each flagged page for competing HTML and HTTP canonicals. Keep one intended target.'),
  'Inconsistent targets': t('Compare the targets within each exact group. Point copies of the same content to one preferred URL.'),
  'Missing declarations': t('Review the pages marked missing and add the intended canonical where appropriate.'),
  'Consistent target': t('The copies agree. Confirm the shared target is the intended URL before changing anything.'),
  Unresolved: t('Check the incomplete evidence before making changes. An unverified target may be valid.'),
};
export const metrics = {
  'Content comparison': comparisonState,
  'Content comparison · depth': r => (r.depth ?? unknown) + ' · ' + comparisonState(r),
  'Content comparison · path': r => {
    let path;
    try { path = new URL(r.url).pathname.split('/'); } catch { return unknown; }
    return (path.length > 2 ? '/' + path[1] + '/' : '/') + ' · ' + comparisonState(r);
  },
  'Content comparison · template': r => (r.template || 'Unclassified') + ' · ' + comparisonState(r),
  [canonicalGroups]: r => r.comparison?.group ? r.comparison.canonical : [],
  [groupMembers]: r => r.comparison?.group || [],
  ...Object.fromEntries(domMetrics.map((name,i)=>[name,r=>{
    const change = r.domChanges?.[i];
    return change?.state ? [change.state,...(change.duplicate?['Multiple declarations']:[])] :
      typeof r.domChanges==='string' ? r.domChanges : 'Missing';
  }])),
  'Canonical declarations': r => r.canonicalEvidence?.state ?? unknown,
  'Canonical × indexability': r => (r.canonicalEvidence?.state ?? unknown)+' · '+(r.indexability || unknown),
  'Followed incoming occurrences': r => band(r.followedOccurrences,[1,5,10,25,100]),
  'Distinct referring pages · all link types': r => r.inlinkCount === 0 && r.followedOccurrences == null
    ? unknown : band(r.inlinkCount,[1,5,10,25,100]),
  'Link score by shortest link distance': r => r.linkScore == null || r.linkDistance == null ? unknown :
    'Distance '+r.linkDistance+' · Score '+band(r.linkScore,[10,25,50,75,90]),
  'Main text · words': r => band(r.wordCount,[100,300,500,1000,2500]),
  'Flesch reading ease · eligible English only': r => band(r.contentStats?.readingEase,[30,50,60,70,80,90]),
  'Title · characters': r => lengthGroup(r.contentStats?.title,r.contentStats?.titles,[30,60,80]),
  'Description · characters': r => lengthGroup(r.contentStats?.description,r.contentStats?.descriptions,[70,120,160]),
  'H1 · characters': r => lengthGroup(r.contentStats?.heading,r.h1Count,[20,60,100]),
  'Image alt · pages with occurrences': r => {
    const images = r.contentStats?.images;
    if (!images) return unknown;
    if (!images.some(Boolean)) return 'No images';
    return imageCategories.filter((_,i)=>images[i]);
  },
  'Language coverage': r => {
    if (!r.languages) return unknown;
    const {html,alternates,truncated} = r.languages;
    if (truncated) return 'Incomplete';
    if (languages(html,false,true).includes('Invalid') || languages(alternates).includes('Invalid')) return 'Invalid';
    return html.length ? alternates.length ? 'Both' : 'HTML only' : alternates.length ? 'Alternates only' : 'Neither';
  },
  'HTML lang': r => languages(r.languages?.html,false,true),
  'Alternate tags': r => languages(r.languages?.alternates),
  'HTML region': r => languages(r.languages?.html,true,true),
  'Alternate regions': r => languages(r.languages?.alternates,true),
};

export const imageCategories = ['Missing alt', 'Empty alt (may be decorative)', 'Nonempty alt', 'Empty alt with presentation or hidden markup'];

export function imageOccurrences(row, label) {
  const values = row.contentStats?.images;
  if (!values) return null;
  const index = imageCategories.indexOf(label);
  return index < 0 ? 0 : values[index] ?? 0;
}

export const budgetNames = ['Total','Images','Scripts','Stylesheets'].map(n=>'Body bytes · '+n);
export function budgetBand(weight,i,limit) {
  const size=weight?.bytes[i];
  if (!Number.isFinite(size)) return 'Unmeasured';
  if (weight.partial[i]) return limit!=null && size>limit ? 'Over · lower bound' : 'Incomplete';
  if (limit==null) return band(size,[102400,512000,1048576,2097152])+' bytes';
  return size>limit?'Over':'Within';
}

export function summarize(limits=[]) {
  const classify={...metrics,...Object.fromEntries(budgetNames.map((name,i)=>[name,r=>budgetBand(r.weights,i,limits[i])]))};
  const groups = new Map(Object.keys(classify).map(name => [name, new Map()]));
  const images = imageCategories.map(() => 0);
  const points = [];
  let total = 0;
  const cohorts = new Map();
  function add(row) {
    total++;
    if (row.comparison?.group) {
      const { group, canonical } = row.comparison;
      if (!cohorts.has(group)) cohorts.set(group, canonical);
    }
    for (const [name, counts] of groups) {
      for (const label of new Set([classify[name](row)].flat())) {
        counts.set(label, (counts.get(label) ?? 0) + 1);
      }
    }
    images.forEach((_, index) => { images[index] += row.contentStats?.images?.[index] ?? 0; });
    if (points.length < 2000 && Number.isFinite(row.linkScore) && Number.isFinite(row.linkDistance)) {
      points.push({linkDistance: row.linkDistance, linkScore: row.linkScore});
    }
  }
  return {add, limits, classify, groups, images, points, cohorts, get total() { return total; }};
}

// Retain at most one drill-down batch for a small inventory. Larger inventories
// are rescanned in bounded chunks using exactly the filters of the summary.
export function distributionSummary(endpoint, selection, limits, signal, progress) {
  return scanSummary(endpoint, selection, summarize(limits), signal, progress);
}

export async function scanSummary(endpoint, selection, summary, signal, progress) {
  const params = new URLSearchParams(selection);
  params.set('limit', 200);
  const cache = [];
  let total;
  async function* scan(offset, localSignal) {
    const request = AbortSignal.any([signal, localSignal]);
    if (total !== undefined && cache.length === total) {
      yield* cache.slice(offset);
      return;
    }
    do {
      params.set('offset', offset);
      const data = await api(endpoint + '?' + params, { signal: request });
      request.throwIfAborted();
      total ??= data.total;
      if (total !== data.total || (!data.rows.length && offset < total) || offset + data.rows.length > total) {
        throw new Error(t('Inventory changed. Reopen distributions.'));
      }
      yield* data.rows;
      offset += data.rows.length;
    } while (offset < total);
  }
  for await (const row of scan(0, signal)) {
    if (total <= 2000) cache.push(row);
    summary.add(row);
    if (summary.total % 200 === 0) progress(summary.total, total);
  }
  return { summary, scan };
}

export function distributionGroups(summary, metric, filter) {
  const groups = summary.groups.get(metric);
  const dom = domMetrics.includes(metric);
  const byGroup = metric === canonicalGroups;
  const groupCounts = new Map();
  if (byGroup) {
    for (const state of summary.cohorts.values()) groupCounts.set(state, (groupCounts.get(state) ?? 0) + 1);
  }
  const excluded = ['Failed', 'Incomplete', 'Missing'];
  const population = byGroup ? summary.cohorts.size :
    dom ? summary.total - excluded.reduce((n, k) => n + (groups.get(k) || 0), 0) : summary.total;
  const label = key => metric.startsWith('Content comparison') || byGroup ? key.split(' · ').map(k => t(k)).join(' · ') : key;
  const term = filter.toLowerCase();
  const matches = [...groups].filter(([key]) => label(key).toLowerCase().includes(term)).sort((a, b) => b[1] - a[1]);
  const rows = matches.slice(0, 100).map(([key, urls]) => ({
    key, label: label(key), urls, count: byGroup ? groupCounts.get(key) : urls, excluded: dom && excluded.includes(key),
  }));
  return { dom, byGroup, population, matched: matches.length, rows };
}

export function distributionColumns(metric) {
  if (metric.startsWith('Content comparison') || metric.startsWith('Duplicate group')) {
    return ['URL', 'Comparison', 'Exact group · matching URLs', 'Group assessment', 'Page canonical evidence'];
  }
  if (budgetNames.includes(metric)) return ['URL', 'Result', 'Bytes', 'Limit', 'Over by', 'Largest subresources · up to 3'];
  if (domMetrics.includes(metric)) return ['URL', 'Change', 'Original', 'Rendered', 'Removed / added targets'];
  if (metric.startsWith('Image alt')) return ['URL', 'Group', 'Image occurrences', 'Examples · up to 3 per page'];
  if (/^(Language|HTML|Alternate)/.test(metric)) return ['URL', 'Group', 'HTML lang', 'Alternate tags'];
  if (/^(Main text|Flesch|Title|Description|H1)/.test(metric)) return ['URL', 'Group', 'Words', 'Title length', 'Description length', 'H1 length', 'Reading ease'];
  return ['URL', 'Group', 'Link score', 'Referring pages', 'Followed occurrences', 'Shortest distance', 'Canonical declarations'];
}

export function distributionCells(row, metric, label, limits) {
  const index = budgetNames.indexOf(metric);
  const limit = limits[index];
  const weights = row.weights;
  if (index >= 0) return [label, weights?.bytes[index], limit,
    limit != null && weights && (!weights.partial[index] || weights.bytes[index] > limit) ? Math.max(0, weights.bytes[index] - limit) : null,
    weights?.largest[index].map(asset => asset.url + ' · ' + asset.bytes).join(' / ') || null];
  const dom = domMetrics.indexOf(metric);
  if (dom >= 0) {
    const change = row.domChanges?.[dom];
    const sample = s => s ? s.count + ' · ' + s.examples.join(' / ') : null;
    return [label, sample(change?.before), sample(change?.after), [change?.removed?.join(', '), change?.added?.join(', ')].join(' / ')];
  }
  if (metric.startsWith('Image alt')) return [label, imageOccurrences(row, label),
    row.contentStats?.imageExamples?.filter(i => i.category === imageCategories.indexOf(label))
      .map(i => '#' + i.position + ' ' + (i.url || t('Source unavailable')) + (i.queryRedacted ? t(' (query hidden)') : '')).join(', ') || null];
  if (/^(Language|HTML|Alternate)/.test(metric)) return [label, row.languages?.html.join(', ') || null,
    (row.languages?.alternates.join(', ') || '—') + (row.languages?.truncated ? t(' (first 128 annotations)') : '')];
  if (/^(Main text|Flesch|Title|Description|H1)/.test(metric)) return [label, row.wordCount, row.contentStats?.title,
    row.contentStats?.description, row.contentStats?.heading, row.contentStats?.readingEase];
  return [label, row.linkScore, row.inlinkCount === 0 && row.followedOccurrences == null ? null : row.inlinkCount,
    row.followedOccurrences, row.linkDistance,
    row.canonicalEvidence?.sources.map(s => s.source + ' · ' + (s.destination || t('Invalid')) + (s.queryRedacted ? t(' (query hidden)') : '')
      + ' · ' + [s.status ? 'HTTP ' + s.status : t('Status unknown'), s.indexability].filter(Boolean).join(' · ')).join(', ') || null];
}

export function distributionExport(group, metric, label, limits) {
  return group.map(row => ({
    url: row.url, metric, group: label, budgetsBytes: limits, weights: row.weights, change: row.domChanges?.[domMetrics.indexOf(metric)], score: row.linkScore,
    referringPages: row.inlinkCount === 0 && row.followedOccurrences == null ? null : row.inlinkCount,
    followedOccurrences: row.followedOccurrences, linkDistance: row.linkDistance,
    comparison: row.comparison, depth: row.depth, template: row.template, canonical: row.canonicalEvidence, indexability: row.indexability, languages: row.languages,
    content: row.contentStats, words: row.wordCount,
    imageOccurrences: metric.startsWith('Image alt') ? imageOccurrences(row, label) : undefined,
  }));
}
