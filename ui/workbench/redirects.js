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
