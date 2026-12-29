export const metrics = {
  'largest-contentful-paint': ['LCP · ms', 2500, 4000],
  'cumulative-layout-shift': ['CLS · unitless', 0.1, 0.25],
  'interaction-to-next-paint': ['INP · ms', 200, 500],
  'first-contentful-paint': ['FCP · ms', 1800, 3000],
  'total-blocking-time': ['Total blocking time · ms'],
  'speed-index': ['Speed Index · ms'],
  'server-response-time': ['Server response · ms'],
};
export function performanceBand(key, value) {
  if (!Number.isFinite(value) || value < 0) return 'Missing';
  const [, low, high] = metrics[key];
  if (low == null) return value < 500 ? '<500 ms' : value < 2000 ? '500–<2000 ms' : '2000+ ms';
  return value <= low ? 'Good' : value <= high ? 'Needs improvement' : 'Poor';
}
