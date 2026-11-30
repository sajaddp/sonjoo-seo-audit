export async function api(path, options) {
  const response = await fetch(path, { cache: 'no-store', ...options });
  if (response.status === 204) return null;
  const data = await response.json();
  if (response.ok) return data;
  const error = new Error(data.error?.message ?? `Request failed (HTTP ${response.status}).`);
  error.status = response.status;
  error.code = data.error?.code;
  error.hint = data.error?.hint;
  error.details = data.error?.details;
  throw error;
}

let info;
export function getInfo() {
  info ??= api('/api/info').catch((error) => {
    info = undefined;
    throw error;
  });
  return info;
}

export function el(tag, attributes = {}, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes ?? {})) {
    if (value == null || (value === false && !name.startsWith('aria-'))) continue;
    if (name.startsWith('on') && typeof value === 'function') element.addEventListener(name.slice(2).toLowerCase(), value);
    else if (name === 'text') element.textContent = value;
    else if (name === 'className') element.className = value;
    else if (name === 'dataset') Object.assign(element.dataset, value);
    else if (name === 'htmlFor') element.htmlFor = value;
    else element.setAttribute(name, value === true && !name.startsWith('aria-') ? '' : value);
  }
  element.append(...children.flat(Infinity).filter((child) => child != null && child !== false));
  return element;
}

const iconPaths = {
  overview: 'M3 3h7v7H3z M14 3h7v4h-7z M3 14h7v7H3z M14 11h7v10h-7z',
  sites: 'M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20z M2 12h20 M12 2c3 3 4 6 4 10s-1 7-4 10c-3-3-4-6-4-10s1-7 4-10z',
  reports: 'M6 3h8l4 4v14H6z M14 3v5h4 M9 12h6 M9 16h6',
  schedule: 'M4 5h16v16H4z M4 10h16 M8 3v4 M16 3v4 M8 14h3 M14 14h2 M8 17h3',
  activity: 'M2 12h4l3-7 4 14 3-7h6',
  book: 'M12 5c-2-2-5-2-9-1v15c4-1 7-1 9 1 2-2 5-2 9-1V4c-4-1-7-1-9 1z M12 5v15',
  code: 'm8 7-5 5 5 5 m8-10 5 5-5 5 m-2-13-4 16',
  heart: 'M12 20 4.5 13C-2 6 7 1 12 7c5-6 14-1 7.5 6z',
  plus: 'M5 12h14 M12 5v14',
  close: 'm6 6 12 12 M18 6 6 18',
  menu: 'M4 6h16 M4 12h16 M4 18h16',
  system: 'M3 4h18v13H3z M8 21h8 M12 17v4',
  sun: 'M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8z M12 2v2 M12 20v2 M2 12h2 M20 12h2 M5 5l1 1 M18 18l1 1 M19 5l-1 1 M6 18l-1 1',
  moon: 'M20 15a9 9 0 0 1-11-11 9 9 0 1 0 11 11z',
  arrow: 'M4 12h15 m-6-6 6 6-6 6',
  upRight: 'M6 18 18 6 M8 6h10v10',
  chevron: 'm9 6 6 6-6 6',
  chevronDown: 'm6 9 6 6 6-6',
  check: 'm5 12 4 4 10-10',
  search: 'M10 17a7 7 0 1 0 0-14 7 7 0 0 0 0 14z m5-2 5 5',
  link: 'm9 15 6-6 m-8 6-2 2c-4 4 1 9 5 5l4-4c2-2 1-4 0-5 m-1-2c-1-1-2-3 0-5l4-4c4-4 9 1 5 5l-2 2',
  download: 'M12 3v12 m-5-5 5 5 5-5 M4 17v4h16v-4',
  clock: 'M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20z M12 6v6l4 2',
  alert: 'M12 3 2 21h20L12 3z M12 9v5 M12 17h.01',
  chart: 'M3 3v18h18 M6 16l5-6 4 3 5-7',
  refresh: 'M20 7v5h-5 M4 17v-5h5 M6 7a7 7 0 0 1 12-1l2 6 M4 12l2 6a7 7 0 0 0 12-1',
};

export function icon(name, size = 20) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('width', size);
  svg.setAttribute('height', size);
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.65');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('focusable', 'false');
  const path = document.createElementNS(svg.namespaceURI, 'path');
  path.setAttribute('d', iconPaths[name] ?? iconPaths.chevron);
  svg.append(path);
  return svg;
}

export function pageHeader({ title, description, actions, breadcrumb }) {
  return el('header', { class: 'page-header' },
    el('div', { class: 'page-heading' }, breadcrumb,
      el('h1', {}, title), description && el('p', { class: 'page-description' }, description)),
    actions && el('div', { class: 'page-actions' }, actions));
}

export function emptyState(title, message, action) {
  return el('div', { class: 'empty-state' }, el('h2', {}, title), message && el('p', {}, message), action);
}

const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
export function formatDate(value) {
  return value && Number.isFinite(Date.parse(value)) ? dateFormat.format(new Date(value)) : '—';
}

export function safeAddress(value) {
  try {
    const url = new URL(value);
    if (['http:', 'https:'].includes(url.protocol) && !url.username && !url.password) return url.href;
  } catch {
    // Older reports may contain relative or malformed addresses.
  }
  return null;
}

export function domainTrendPath(domain, limit) {
  // The trend endpoint accepts literal IPv6 hostnames in the path.
  const key = /^\[[a-f\d:.]+\]$/i.test(domain) ? domain : encodeURIComponent(domain);
  return `/api/domains/${key}/trend?limit=${limit}`;
}

export const reportHref = (id, retained = false) => `/${retained ? 'runs' : 'audits'}/${encodeURIComponent(id)}`;

export function table(labels, rows, { label } = {}) {
  return el('div', { class: 'table-scroll', role: label ? 'region' : null, 'aria-label': label, tabindex: label ? 0 : null },
    el('table', {}, el('thead', {}, el('tr', {}, labels.map((name) => el('th', { scope: 'col' }, name)))),
      el('tbody', {}, rows.map((row) => el('tr', {}, row.map((field) => el('td', {}, field ?? '—')))))));
}
