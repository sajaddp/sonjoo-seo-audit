import { t } from './locale.js';
import { api, el, table } from './core.js';
import { action, field } from './enrichment.js';
import { download } from './tools.js';

export function redirectRules(text, origin, format, code, crossOrigin) {
  const paths = new Map();
  if (![301, 302, 307, 308].includes(code) || (['Next.js', 'Vercel'].includes(format) && code < 307))
    throw Error('Choose a supported status. Next.js and Vercel use 307 or 308 here.');
  const rows = text.trim().split(/\r?\n/);
  if (rows.length > 500) throw Error('Review up to 500 mappings at once.');
  for (const [i, row] of rows.entries()) {
    const pair = row.trim().split(/\s+/);
    if (pair.length !== 2) throw Error('Expected source and final target on line ' + (i + 1));
    const [from, to] = pair.map((raw) => {
      if (!/^https?:\/\/[^\s/?#]+\/[a-z\d._~+/-]*$/i.test(raw) || /\/\.{1,2}(\/|$)/.test(raw))
        throw Error('Use plain HTTP paths without queries, fragments or template substitutions on line ' + (i + 1));
      const u = new URL(raw);
      if (u.username || u.password || !/^[a-z0-9.-]+(:\d+)?$/i.test(u.host))
        throw Error('Unsafe address on line ' + (i + 1));
      return u;
    });
    if (from.origin !== origin) throw Error('The redirect source must belong to ' + origin);
    if (to.origin !== origin && !crossOrigin) throw Error('Confirm the destination origin change.');
    if (paths.has(from.pathname) && paths.get(from.pathname) !== to.href)
      throw Error('Conflicting destinations for ' + from.pathname);
    if (['Vercel', 'Next.js'].includes(format) && from.pathname.includes('+'))
      throw Error('Pattern syntax is unsupported for this source.');
    paths.set(from.pathname, to.href);
  }
  const rules = [...paths].map(([source, destination]) => {
    const target = new URL(destination);
    if (target.origin === origin && paths.has(target.pathname))
      throw Error('Resolve the redirect chain or cycle through ' + target.pathname);
    if (format === 'Apache')
      return 'RedirectMatch ' + code + ' "^' + source.replace(/[.+]/g, '\\$&') + '$" "' + destination + '"';
    if (format === 'Nginx') return 'location = ' + source + ' { return ' + code + ' ' + destination + '; }';
    return { source, destination, permanent: code === 308 };
  });
  return typeof rules[0] === 'string'
    ? rules.join('\n')
    : JSON.stringify(format === 'Vercel' ? { redirects: rules } : rules, null, 2);
}

export function redirectPanel(endpoint, selection, site) {
  const rows = el('div', { class: 'stack' });
  const mappings = el('textarea', {
    rows: 5,
    maxlength: 100000,
    placeholder: 'https://site.test/old https://site.test/new',
  });
  const origin = new URL(site).origin;
  const format = el(
    'select',
    {},
    ['Apache', 'Nginx', 'Next.js', 'Vercel'].map((v) => new Option(v, v))
  );
  const code = el(
    'select',
    {},
    new Option('Choose status', ''),
    ...[301, 302, 307, 308].map((n) => new Option(n + ' · ' + ([301, 308].includes(n) ? 'permanent' : 'temporary'), n))
  );
  const consent = el('input', { type: 'checkbox' });
  const preview = el('div', { role: 'status' });
  const clear = () => preview.replaceChildren();
  const review = el(
    'div',
    { class: 'stack', oninput: clear },
    field('Reviewed mappings · one source and destination per line', mappings),
    el(
      'div',
      { class: 'row' },
      field('Server', format),
      field('Response', code),
      el('label', {}, consent, ' Allow destination origin changes')
    ),
    el(
      'p',
      {},
      'Plain paths only. Apply to ' +
        origin +
        ' only. 307 and 308 preserve the method. 301 and 302 may convert POST to GET. Next.js output is the redirects array. Test trailing slash and query behavior before deploying.'
    ),
    action('Preview rules', () => {
      try {
        const text = redirectRules(mappings.value, origin, format.value, Number(code.value), consent.checked);
        preview.replaceChildren(
          el('pre', {}, text),
          action('Download rules', () => download('redirects.txt', text))
        );
      } catch (e) {
        preview.textContent = e.message;
      }
    }),
    preview
  );
  const root = el(
    'details',
    { class: 'investigation-disclosure' },
    el('summary', {}, t('Redirecting links and rules')),
    el('div', { class: 'stack investigation-disclosure-body' }, rows, review)
  );
  let revision = 0;
  async function load(offset = 0) {
    const query = new URLSearchParams(selection());
    query.set('view', 'redirects');
    query.set('offset', offset);
    query.set('limit', 50);
    const id = ++revision;
    rows.textContent = 'Reading observed links…';
    try {
      const data = await api(endpoint + '?' + query);
      if (id !== revision) return;
      const c = data.coverage.redirects;
      query.delete('offset');
      query.delete('limit');
      query.set('export', 'csv');
      rows.replaceChildren(
        el(
          'p',
          {},
          c.referrers +
            ' referring pages · ' +
            c.targets +
            ' redirecting destinations · ' +
            c.checked +
            ' checked pairs · ' +
            c.excluded +
            ' excluded · ' +
            c.unresolved +
            ' unresolved. Update links on referring pages directly where possible.'
        ),
        el('a', { href: endpoint + '?' + query }, 'Export redirect pairs'),
        table(
          [...data.columns, 'Migration'],
          data.rows.map(([from, url, initial, final, last, hops]) => [
            from,
            url,
            initial,
            final ?? t('Partial'),
            last ?? '—',
            el('details', {}, el('summary', {}, 'Hops'), el('pre', {}, hops)),
            final && last >= 200 && last < 300 && new URL(url).origin === origin
              ? action('Add mapping', () => {
                  mappings.value += (mappings.value ? '\n' : '') + url + ' ' + final;
                  clear();
                  mappings.focus();
                })
              : 'Review manually',
          ]),
          { label: 'Redirecting links' }
        ),
        offset > 0 && action('Previous pairs', () => load(offset - 50)),
        offset + 50 < data.total && action('More pairs', () => load(offset + 50))
      );
    } catch (e) {
      rows.textContent = e.message;
    }
  }
  root.ontoggle = () => {
    if (root.open) load();
  };
  return root;
}
