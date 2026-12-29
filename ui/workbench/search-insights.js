export function queryRows(byQuery) {
  return Object.entries(byQuery).flatMap(([query, pages]) => Object.entries(pages)
    .filter(([, row]) => row.impressions > 0).map(([url, row]) => ({ query, url, ...row })))
    .sort((a, b) => b.impressions - a.impressions);
}

const segmenter = new Intl.Segmenter(undefined, { granularity: 'word' });
function words(text) {
  return Array.from(segmenter.segment(text.normalize('NFC').toLowerCase()), part => part.isWordLike ? part.segment : '').filter(Boolean);
}

export function missingTerms(query, text) {
  const present = new Set(words(text));
  return [...new Set(words(query))].filter(word => !present.has(word));
}

export function contentEvidence(query, sample) {
  if (!sample?.body?.trim() || sample.bodyMethod !== 'visible-blocks') return null;
  const terms = new Set(words(query));
  const body = sample.body;
  const hits = [];
  const found = new Set();
  for (const { segment, index, isWordLike } of segmenter.segment(body)) {
    if (!isWordLike) continue;
    const token = segment.normalize('NFC').toLowerCase();
    if (terms.has(token)) {
      hits.push(index);
      found.add(token);
    }
  }
  const headings = sample.headings?.filter(heading => words(heading).some(word => terms.has(word))) ?? [];
  const absent = [...terms].filter(word => !found.has(word));
  // Prefer a short passage with several matching words.
  let start = 0;
  let best = 0;
  for (let i = 0, left = 0; i < hits.length; i++) {
    while (hits[i] - hits[left] > 160) left++;
    if (i - left + 1 > best) {
      best = i - left + 1;
      start = Math.max(0, hits[left] - 40);
    }
  }
  if (/[\uDC00-\uDFFF]/.test(body[start])) start--;
  const end = start + 240;
  const excerpt = (start ? '…' : '') + body.slice(start, /[\uDC00-\uDFFF]/.test(body[end]) ? end + 1 : end)
    + (body.length > end ? '…' : '');
  return { absent, headings, excerpt, hits: hits.length, limited: sample.bodyLimited !== false || sample.headingsLimited !== false || !sample.headings };
}

function band(position) {
  if (!(position >= 1)) return 'Unknown';
  if (position < 4) return '1–<4';
  if (position < 11) return '4–<11';
  return position < 21 ? '11–<21' : '21+';
}

const enough = (size, impressions) => size >= 3 && impressions >= 100;
export function ctrAnalysis(rows, terms, segment, search) {
  const groups = new Map();
  const matches = [];
  for (const row of rows) {
    const query = row.query.toLowerCase();
    if (segment !== 'all' && (!terms.length || terms.some(term => query.includes(term)) !== (segment === 'brand'))) continue;
    const key = band(row.position);
    if (!groups.has(key)) groups.set(key, { band: key, peers: 0, peerClicks: 0, peerImpressions: 0, samples: 0, clicks: 0, impressions: 0 });
    const group = groups.get(key);
    group.peers++;
    group.peerClicks += row.clicks;
    group.peerImpressions += row.impressions;
    if (!query.includes(search) && !row.url.toLowerCase().includes(search)) continue;
    group.samples++;
    group.clicks += row.clicks;
    group.impressions += row.impressions;
    matches.push(row);
  }
  const bands = [...groups.values()].filter(g => g.samples).sort((a, b) => (parseInt(a.band) || Infinity) - (parseInt(b.band) || Infinity));
  for (const g of bands) {
    g.ctr = g.clicks / g.impressions;
    g.baseline = g.band !== 'Unknown' && enough(g.peers, g.peerImpressions) ? g.peerClicks / g.peerImpressions : null;
    g.gap = g.baseline == null || g.impressions < 10 ? null : (g.ctr - g.baseline) * 100;
  }
  const details = matches.map(row => {
    const key = band(row.position);
    const group = groups.get(key);
    const peers = group.peers - 1;
    const peerImpressions = group.peerImpressions - row.impressions;
    const baseline = key !== 'Unknown' && enough(peers, peerImpressions)
      ? (group.peerClicks - row.clicks) / peerImpressions : null;
    const ctr = row.clicks / row.impressions;
    const gap = baseline == null || row.impressions < 10 ? null : (ctr - baseline) * 100;
    return { ...row, band: key, ctr, baseline, gap, peers, peerImpressions };
  });
  details.sort((a, b) => (a.gap ?? Infinity) - (b.gap ?? Infinity));
  return { bands, details };
}

export function compareQueries({ byQuery, comparison }) {
  const { totals, previousTotals, previousRows } = comparison;
  const keys = new Set([totals, previousTotals, byQuery, previousRows].flatMap(data => Object.keys(data)));
  const get = (data, name) => Object.hasOwn(data, name) ? data[name] : null;
  return Array.from(keys, query => {
    const before = get(previousTotals, query);
    const after = get(totals, query);
    const old = get(previousRows, query) ?? {};
    const current = get(byQuery, query) ?? {};
    const pages = Array.from(new Set([...Object.keys(old), ...Object.keys(current)]), url =>
      ({ url, before: old[url], after: current[url] }));
    const changes = pages.filter(p => p.before && p.after).map(p => p.after.clicks - p.before.clicks);
    const shift = changes.some(v => v < 0) && changes.some(v => v > 0);
    const delta = before && after ? after.clicks - before.clicks : null;
    return { query, before, after, pages, shift, delta };
  }).sort((a, b) => (a.delta ?? Infinity) - (b.delta ?? Infinity));
}

// Grouped repairs can share pages across rules. Page totals come from the
// independent page report, never a sum of the more selective query rows.
export function repairExposure(performance, fixes) {
  const { rows, repairs, queries } = performance;
  const driving = new Map();
  const queriesLimited = queries?.truncated;
  for (const row of queryRows(queries?.byQuery ?? {})) {
    if (!driving.has(row.url)) driving.set(row.url, []);
    driving.get(row.url).push(row);
  }
  const scores = new Map();
  for (const fix of fixes) {
    if (fix.reviewState === 'needs-verification' || fix.targetScope === 'site') continue;
    const ids = new Set((fix.affectedRuleIds ?? [fix.ruleId]).flatMap(rule => repairs[rule] ?? []));
    const pages = Array.from(ids, id => rows[id]);
    scores.set(fix.ruleId, {
      pages, clicks: pages.reduce((n, r) => n + Number(r[6]), 0),
      impressions: pages.reduce((n, r) => n + Number(r[7]), 0),
    });
  }
  function detail(fix, metric) {
    const score = scores.get(fix.ruleId);
    if (!score) return null;
    const index = metric === 'clicks' ? 6 : 7;
    const pages = [...score.pages].sort((a, b) => b[index] - a[index]);
    if (!pages.length) return null;
    return { pages, score, affected: fix.affectedUrls, driving, limited: queriesLimited };
  }
  return { scores, detail };
}
