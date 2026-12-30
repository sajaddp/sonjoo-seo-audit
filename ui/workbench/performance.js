import { fieldAddress } from './tools.js';

export const metrics = {
  'largest-contentful-paint': ['LCP · ms', 2500, 4000],
  'cumulative-layout-shift': ['CLS · unitless', 0.1, 0.25],
  'interaction-to-next-paint': ['INP · ms', 200, 500],
  'first-contentful-paint': ['FCP · ms', 1800, 3000],
  'total-blocking-time': ['Total blocking time · ms'],
  'speed-index': ['Speed Index · ms'],
  'server-response-time': ['Server response · ms'],
};
export function performanceRanges(key) {
  return metrics[key][1] == null ? ['<500 ms', '500–<2000 ms', '2000+ ms'] : ['Good', 'Needs improvement', 'Poor'];
}
export function performanceBand(key, value) {
  if (!Number.isFinite(value) || value < 0) return 'Missing';
  const [, low, high] = metrics[key];
  if (low == null) return value < 500 ? '<500 ms' : value < 2000 ? '500–<2000 ms' : '2000+ ms';
  return value <= low ? 'Good' : value <= high ? 'Needs improvement' : 'Poor';
}

export function recordedBand(key, value, syntheticInpMs) {
  if (key === 'interaction-to-next-paint' && !Number.isFinite(value) && Number.isFinite(syntheticInpMs)) {
    return 'Synthetic interaction';
  }
  return performanceBand(key, value);
}

// Resolve one sample per inventory URL and source/device, newest first.
// Only addresses with a recorded CrUX observation need a deduplication entry.
export function performanceMeasures(source, device, samples) {
  const field = source === 'crux';
  const address = field ? fieldAddress : url => url;
  const samplesByUrl = new Map(), owners = new Map();
  for (const row of samples) {
    if (row?.source !== source || row.device !== device || typeof row.url !== 'string') continue;
    const key = address(row.url);
    if (!samplesByUrl.has(key)) samplesByUrl.set(key, field ? { ...row, url: key } : row);
  }
  const fields = { 'largest-contentful-paint': 'lcpMs', 'cumulative-layout-shift': 'cls', 'interaction-to-next-paint': 'inpMs' };
  const keys = source === 'browser' || field ? Object.keys(fields) : Object.keys(metrics).filter(key => key !== 'interaction-to-next-paint');
  return keys.map(key => {
    const [label, good, poor] = metrics[key];
    return {
      label, good, poor,
      order: performanceRanges(key),
      read(row) {
        const id = address(row.url);
        const sample = samplesByUrl.get(id);
        if (field && sample) {
          if (!owners.has(id)) owners.set(id, row.url);
          if (owners.get(id) !== row.url) return { band: 'Query variant' };
        }
        if (source === 'browser') {
          if (row.measurement === 'fetch-failed' || row.domChanges === 'Failed') return { band: 'Failed' };
          const value = row[fields[key]];
          const band = recordedBand(key, value, row.syntheticInpMs);
          return { band, value: band === 'Synthetic interaction' ? row.syntheticInpMs : value };
        }
        const value = sample?.metrics?.[key];
        const band = sample?.error ? 'Failed' : sample?.unavailableRequests ? 'Partial local run'
          : sample?.scope === 'origin' ? 'Origin fallback' : performanceBand(key, value);
        return { band, value, evidence: sample };
      },
    };
  });
}
