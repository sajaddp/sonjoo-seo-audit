import { mount } from 'svelte';
import { t } from './locale.js';
import { api, el } from './core.js';
import Logs from '../studio/src/integrations/Logs.svelte';

export function renderLogs(main) {
  main.replaceChildren();
  mount(Logs, { target: main });
}

export function counting(value) {
  const summary = t('{raw} raw project requests · {adjusted} counted.', value);
  return value.rotations.length ? summary + ' ' + t('Review possible overlaps in Data Import.') : summary;
}

export function evidenceSources(verification) {
  return [
    ...verification.feeds.map(feed => [feed.source, feed.state, feed.fetchedAt ?? t('Evidence unavailable')]),
    ...(verification.dnsLimited ? [[t('DNS limit reached. Additional addresses have unknown identity.')]] : []),
    ...verification.dns.map(item => [item.source, item.method, item.state, item.checkedAt]),
    ...verification.static.map(item => [item.bot, item.method, item.source]),
    ...verification.ownership.map(item => ['AS' + item.asn, item.method, t('{count} requests checked', { count: item.events })]),
  ].map(parts => parts.join(' · '));
}

export function logRequest(body, signal) {
  return api('/api/logs', { signal, method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}

export const nameHint = t('Use 1–64 lowercase letters, digits, hyphens or underscores.');

export const chartNames = { requests: 'Requests', urls: 'Distinct URLs', classes: 'HTTP responses by class',
  bytes: 'Transferred bytes', duration: 'Mean duration (µs)' };
export const groups = { bot: 'Crawler', ai: 'AI source, day and landing page', agent: 'Unrecognized agents', device: 'Googlebot device', ip: 'IP address', url: 'URL path', variant: 'URL variant', directory: 'Directory',
    country: 'Estimated country', day: 'Day', hour: 'Hour', status: 'Status code', source: 'Source file', event: 'Request' };
export const counts = values => Object.entries(values).map(([k, v]) => k + ' · ' + v.toLocaleString()).join(', ');

export function exportPage(data, filename) {
  const json = JSON.stringify(data, (key, value) => key === 'detail' || key === 'destinationDetail' ? undefined : value, 2);
  const href = URL.createObjectURL(new Blob([json], { type: 'application/json' }));
  el('a', { href, download: filename }).click();
  setTimeout(() => URL.revokeObjectURL(href), 1000);
}
