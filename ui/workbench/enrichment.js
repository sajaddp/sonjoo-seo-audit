import { api } from './core.js';

export const post = (body, signal) =>
  api('/api/measurements', {
    method: 'POST',
    signal,
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });

export async function selectionRows(endpoint, selection, limit = 1000, signal) {
  const params = new URLSearchParams(selection());
  const rows = [];
  let total;
  do {
    params.set('offset', rows.length);
    params.set('limit', Math.min(200, limit - rows.length));
    const data = await api(endpoint + '?' + params, { signal });
    total = data.total;
    if (!data.rows.length) break;
    rows.push(...data.rows);
  } while (rows.length < Math.min(limit, total));
  return { rows, total };
}

export function matchLanding(urls, data) {
  const key = (url) => {
    const u = url instanceof URL ? url : new URL(url);
    return u.host.toLowerCase() + u.pathname + u.search;
  };
  const pages = new Map();
  for (const url of urls) pages.set(key(url), pages.has(key(url)) ? null : url);
  const seen = new Set();
  const unique = new Map((data.rows || []).map(row => [JSON.stringify(row.dimensionValues.map(v => v.value)), row]));
  const matches = Array.from(unique.values(), (row) => {
    const [hostname, path] = row.dimensionValues.map((v) => v.value);
    const address = URL.parse('https://' + hostname + path);
    const k = path.startsWith('/') && address?.host === hostname.toLowerCase() ? key(address) : null;
    const url = pages.get(k);
    if (pages.has(k)) seen.add(k);
    return {
      url: url || hostname + path,
      state: url ? 'Matched' : pages.has(k) ? 'Ambiguous' : 'Unmatched',
      sessions: row.metricValues[0]?.value,
      events: row.metricValues[1]?.value,
    };
  });
  return matches.concat(urls.filter((u) => !seen.has(key(u))).map((url) => ({ url, state: 'Missing' })));
}

export async function landingCandidates(run, search, analytics) {
  const { origin, host } = new URL(run.url);
  const candidates = new Map();
  let excluded = 0;
  const inputs = [];
  for (const [status, , , , , page] of search ?? []) {
    if (status === 'matched' || status === 'unmatched') inputs.push([page, 'gsc', status]);
  }
  for (const row of analytics ?? []) {
    const hostname = String(row?.dimensionValues?.[0]?.value ?? '');
    const path = String(row?.dimensionValues?.[1]?.value ?? '');
    if (hostname.toLowerCase() === host && path.startsWith('/')) inputs.push([origin + path, 'ga4']);
    else excluded++;
  }
  for (let i = 0; i < inputs.length; i += 500) {
    const batch = inputs.slice(i, i + 500);
    const normalized = await api('/api/landing-pages/preview', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ ...run, urls: batch.map(([url]) => url) }),
    });
    normalized.forEach((url, index) => {
      if (!url) { excluded++; return; }
      if (!candidates.has(url)) candidates.set(url, { sources: new Set() });
      const item = candidates.get(url);
      const [, source, match] = batch[index];
      item.sources.add(source);
      if (match && item.match !== 'matched') item.match = match;
    });
  }
  return { candidates, excluded };
}

export function disavow(text) {
  const domains = new Set(),
    urls = new Set(),
    lines = new Set(),
    invalid = [];
  text.split(/\r?\n/).forEach((raw, i) => {
    const line = raw.trim();
    if (!line) return;
    if (line.startsWith('#')) {
      lines.add(line);
      return;
    }
    try {
      if (line.startsWith('domain:')) {
        const rawDomain = line.slice(7);
        if (!/^[\p{L}\p{M}\p{N}.-]+$/u.test(rawDomain)) throw Error();
        const domain = new URL('https://' + rawDomain).hostname;
        if (
          domain.length > 253 ||
          !domain.includes('.') ||
          domain.split('.').some((s) => !/^([a-z0-9]|[a-z0-9][a-z0-9-]{0,61}[a-z0-9])$/.test(s)) ||
          /^\d+$/.test(domain.split('.').at(-1))
        )
          throw Error();
        domains.add(domain);
        lines.add('domain:' + domain);
      } else {
        const u = new URL(line);
        if (
          !/^https?:\/\/[^/]/i.test(line) ||
          /[\s\\\x00-\x1f]/.test(line) ||
          u.username ||
          u.password ||
          line.length > 2048 || u.href.length > 2048
        )
          throw Error();
        urls.add(u.href);
        lines.add(u.href);
      }
    } catch {
      invalid.push(i + 1);
    }
  });
  const overlap = [...urls].filter((s) => {
    const labels = new URL(s).hostname.split('.');
    return labels.some((_, i) => domains.has(labels.slice(i).join('.')));
  });
  return { text: [...lines].join('\n') + '\n', invalid, overlap, domains: domains.size, urls: urls.size };
}
