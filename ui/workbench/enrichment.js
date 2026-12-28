import { t } from './locale.js';
import { api, counted, el, startAudit, table } from './core.js';
import { download } from './tools.js';

export const post = (body, signal) =>
  api('/api/measurements', {
    method: 'POST',
    signal,
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
export const field = (label, control) => el('label', { class: 'field' }, label, control);
export const action = (label, run) => el('button', { type: 'button', onclick: run }, label);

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

async function landingCandidates(run, search, analytics) {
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

export function landingPageCrawl({ base, result, audit, id }) {
  const url = result.url ?? audit?.startUrl;
  const scope = { url, sourceAuditId: id, crawl: true, staging: false };
  const status = el('p', { role: 'status' });
  const preview = el('div', { class: 'stack' });
  const load = action(t('Preview landing pages'), async () => {
    load.disabled = true;
    preview.replaceChildren();
    status.textContent = t('Loading…');
    try {
      const warnings = [];
      let performance, ga;
      try {
        performance = (await api(base + '/search-console'))?.performance;
      } catch (error) { warnings.push('Search Console: ' + error.message); }
      try {
        ga = JSON.parse(localStorage.getItem('sonjoo.ga4.' + base + '/crawl'));
        if (ga && !Array.isArray(ga.data?.rows)) throw Error(t('No snapshot saved.'));
      } catch (error) { ga = null; warnings.push('GA4: ' + error.message); }
      for (const warning of warnings) preview.append(el('p', {}, warning));
      const { candidates, excluded } = await landingCandidates(scope, performance?.rows, ga?.data?.rows);
      const rows = [...candidates].sort((a, b) => Number(b[1].match === 'unmatched') - Number(a[1].match === 'unmatched'));
      status.textContent = t('Unique URLs: {count} · Excluded: {excluded}', { count: rows.length, excluded });
      if (!rows.length) return;
      const selected = new Map();
      let starting = false;
      const list = el('div', { class: 'stack' });
      const budget = el('input', { type: 'number', min: 1, required: true,
        value: result.run?.maxPages ?? 50 });
      const submit = el('button', { type: 'submit', class: 'primary', disabled: true }, t('Start linked crawl'));
      const count = el('span', { role: 'status' });
      const refresh = () => {
        count.textContent = t('{count} selected', { count: selected.size });
        submit.disabled = starting || selected.size === 0 || selected.size > 1000;
      };
      function draw(offset) {
        const batch = rows.slice(offset, offset + 25);
        const checks = batch.map(([address, { sources, match }]) => {
          const check = el('input', { type: 'checkbox', checked: selected.has(address), 'aria-label': address });
          check.onchange = () => {
            if (check.checked) selected.set(address, [...sources]);
            else selected.delete(address);
            refresh();
          };
          return [check, el('bdi', {}, address), [...sources].map(s => s === 'gsc' ? 'Search Console' : 'GA4').join(', '),
            match ? t(match === 'matched' ? 'Matched' : 'Unmatched') : '—'];
        });
        const grid = table([t('Select'), t('URL'), t('Source'), t('Search Console match')], checks, { label: t('Landing pages') });
        grid.classList.add('landing-preview');
        list.replaceChildren(grid, el('div', { class: 'row' },
          action(t('Select this page'), () => {
            for (const [check] of checks) { check.checked = true; check.onchange(); }
          }),
          offset > 0 && action(t('Previous'), () => draw(offset - 25)),
          offset + batch.length < rows.length && action(t('Next'), () => draw(offset + 25))));
        if (list.isConnected) grid.focus();
      }
      draw(0);
      refresh();
      const form = el('form', { class: 'stack' }, list, el('div', { class: 'row' },
        field(t('Page budget'), budget), count, submit));
      form.onsubmit = async event => {
        event.preventDefault();
        if (submit.disabled) return;
        starting = load.disabled = submit.disabled = true;
        try {
          const run = await startAudit(JSON.stringify({ ...scope, save: true,
            maxPages: budget.valueAsNumber, landingPages: Object.fromEntries(selected) }));
          if (run) location.assign('/activity?' + new URLSearchParams({ run: run.runId, open: 'report' }));
        } catch (error) {
          status.textContent = error.message;
        } finally { starting = load.disabled = false; refresh(); }
      };
      if (performance) preview.append(el('p', {}, performance.source));
      if (ga) preview.append(el('p', {}, 'GA4 · ' + ga.property + ' · ' + ga.start + ' – ' + ga.end));
      preview.append(el('p', {}, t('Choose up to 1,000 URLs. The new saved crawl shares one page budget across links, sitemaps and selected URLs.')), form);
    } catch (error) {
      status.textContent = error.message;
    } finally { load.disabled = false; }
  });
  return el('div', { class: 'stack' },
    el('p', {}, t('Use Search Console data from this audit or save a GA4 snapshot above. Preview only reads local data.')),
    el('bdi', {}, url),
    el('p', {}, t('Uses this audit’s filters. For a different origin, audit its final URL first. Robots rules are checked during the crawl.')),
    el('div', { class: 'row' }, load, status), preview);
}

export function inspectionBatch(base, selection) {
  const postLocal = (path, body) => api(path, {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
  const property = el('select', { required: true });
  const budget = el('input', { type: 'number', min: 1, max: 100, required: true, value: 10 });
  const feedback = el('p', { role: 'status' });
  const output = el('div', { class: 'stack' });
  const settings = el('a', { href: '/settings', hidden: true }, t('Connect Google Search Console'));
  const check = action(t('Load verified properties'), async () => {
    reset();
    check.disabled = true;
    try {
      let session = await postLocal('/api/search-console', { action: 'status' });
      if (session.connected && !session.properties?.length) {
        session = await postLocal('/api/search-console', { action: 'properties' });
      }
      const sites = session.properties ?? [];
      property.replaceChildren(...sites.map(site => new Option(site, site)));
      settings.hidden = Boolean(sites.length);
      controls.hidden = !sites.length;
      feedback.textContent = sites.length ? '' : session.connected
        ? t('No verified properties available for this account.')
        : t('Connect to Google and select a verified property, or choose another option.');
    } catch (error) { feedback.textContent = error.message; }
    finally { check.disabled = false; }
  });
  let revision = 0;
  function reset() {
    revision++;
    output.replaceChildren();
    feedback.textContent = '';
    budget.disabled = preview.disabled = check.disabled = property.disabled = false;
  }
  property.onchange = reset;
  const preview = action(t('Preview inspections'), async () => {
    reset();
    const version = revision;
    const site = property.value;
    if (!site || !property.reportValidity()) return;
    preview.disabled = check.disabled = property.disabled = true;
    feedback.textContent = t('Loading…');
    try {
      const { rows, total } = await selectionRows(base + '/crawl', selection, 100);
      if (version !== revision) return;
      const urls = [...new Set(rows.map(row => row.url))];
      const data = await postLocal(base + '/search-console', { action: 'inspectionPreview', property: site, urls });
      if (version !== revision) return;
      const records = urls.map(url => {
        const values = data.pages[url];
        return { url, values, state: values ? 'Retained' : values === null ? 'Pending' : 'Excluded' };
      });
      const pending = records.filter(row => row.state === 'Pending');
      const estimate = el('span', { role: 'status' });
      const status = el('p', { role: 'status' });
      const grid = el('div', { class: 'inspection-preview' });
      const headers = ['URL', 'Lookup', 'Google verdict', 'Coverage', 'Indexing state', 'Google-selected canonical', 'Last Google crawl', 'Lookup time (UTC)'];
      const cells = row => [row.url, row.state, ...(row.values ?? Array(6).fill(''))];
      const save = action(t('Download results'), () => {
        download('url-inspection.json', JSON.stringify({ property: site,
          results: records.map(row => Object.fromEntries(cells(row).map((value, i) => [headers[i], value]))) }, null, 2));
      });
      let stopped = false;
      const stop = action(t('Cancel'), () => {
        stopped = true;
        stop.disabled = true;
        status.textContent = t('Stopping after the current request…');
      });
      stop.hidden = true;
      const render = () => {
        const next = new Set(pending.slice(0, budget.validity.valid ? budget.valueAsNumber : 0));
        feedback.textContent = t('{selected} of {total} rows · {excluded} excluded · {count} new requests', {
          selected: rows.length, total, excluded: data.excluded.length, count: pending.length,
        });
        estimate.textContent = t('Requests this run: {count}', { count: next.size });
        grid.replaceChildren(table(headers.map(h => t(h)), records.map(row =>
          cells(row).map((cell, index) => {
            if (index === 1) return next.has(row) ? el('strong', {}, t('Next request')) : t(cell);
            return el('bdi', {}, cell || '—');
          })), { label: t('URL inspection') }));
        run.disabled = !next.size;
      };
      budget.oninput = render;
      const run = action(t('Send to Google'), async () => {
        if (run.disabled || !budget.reportValidity() || !pending.length) return;
        const limit = Math.min(budget.valueAsNumber, pending.length);
        stopped = false;
        run.disabled = preview.disabled = check.disabled = budget.disabled = property.disabled = true;
        stop.hidden = stop.disabled = false;
        let message = '';
        for (let i = 0; i < limit; i++) {
          if (version !== revision || !output.isConnected || stopped) break;
          const row = pending[0];
          status.textContent = t('Request {current} of {total}', { current: i + 1, total: limit });
          try {
            const result = await postLocal(base + '/search-console', { action: 'inspect', property: site, url: row.url, pendingOnly: true });
            row.values = result.values;
            row.state = result.retained ? 'Retained' : result.unavailable ? 'Unavailable' : 'Fresh';
          } catch (error) {
            if ([401, 409, 429].includes(error.status)) {
              message = error.message;
              break;
            }
            row.state = error.status === 403 ? 'Denied' : error.status === 422 ? 'Unavailable' : 'Failed';
          }
          pending.shift();
          if (version !== revision || stopped || i + 1 === limit) break;
          await new Promise(resolve => setTimeout(resolve, 200));
        }
        if (version !== revision) return;
        stop.hidden = true;
        preview.disabled = check.disabled = budget.disabled = property.disabled = false;
        status.textContent = [message, t('{count} pending', { count: pending.length })].filter(Boolean).join(' · ');
        run.textContent = t('Resume inspections');
        render();
      });
      render();
      output.append(el('bdi', {}, site),
        el('p', {}, t('Check Google’s recorded index status. Google receives the full URL, including query parameters.')),
        field(t('Request limit per run'), budget),
        el('div', { class: 'row' }, estimate, run, stop, save), status, grid);
    } catch (error) { feedback.textContent = error.message; }
    finally {
      if (version === revision) check.disabled = property.disabled = preview.disabled = false;
    }
  });
  const controls = el('div', { class: 'row', hidden: true }, field(t('Search Console property'), property), preview);
  return { reset, form: el('div', { class: 'stack' },
    el('p', {}, t('Preview the first 100 filtered URLs locally. Only pending URLs are sent to Google when you start. Results are index snapshots, not live tests.')),
    el('div', { class: 'row' }, check, settings), controls, feedback, output) };
}

function analytics(endpoint, selection, urlLink) {
  const property = el('input', { inputmode: 'numeric', pattern: '[0-9]+', required: true });
  const start = el('input', { type: 'date', required: true });
  const end = el('input', { type: 'date', required: true });
  const file = el('input', { type: 'file', accept: '.json' });
  const status = el('p', { role: 'status' });
  const output = el('div', { class: 'stack' });
  const key = 'sonjoo.ga4.' + endpoint;
  const budget = el('input', { type: 'number', min: 1, max: 20, value: 1, required: true });
  let partial, stopped;
  const cancel = action(t('Cancel'), () => {
    stopped = cancel.disabled = true;
    status.textContent = t('Stopping after the current request…');
  });
  cancel.hidden = true;
  const check = async () => {
    try {
      status.textContent = (await post({ action: 'status' })).connected
        ? 'Connected with read-only access.'
        : t('Choose your Desktop app JSON to connect.');
    } catch (e) {
      status.textContent = e.message;
    }
  };
  file.onchange = async () => {
    try {
      const client = file.files[0];
      if (!client || client.size > 16384) throw Error(t('Choose a Desktop app JSON.'));
      const { client_id, client_secret } = JSON.parse(await client.text()).installed;
      const data = await post({ action: 'connect', installed: { client_id, client_secret } });
      status.replaceChildren(
        el('a', { href: data.authorizationUrl, target: '_blank', rel: 'noreferrer' }, 'Authorize Google Analytics'),
        ' then return and check access.'
      );
    } catch {
      status.textContent = t('Cannot connect. Check the Desktop app JSON.');
    } finally {
      file.value = '';
    }
  };
  const display = async (snapshot, filters = selection().toString()) => {
    const query = new URLSearchParams(filters);
    const { rows, total } = await selectionRows(endpoint, () => query, 20000);
    if (query.toString() !== selection().toString()) throw Error('Page filters changed. Reload the Analytics data.');
    const data = snapshot.data;
    const matches = matchLanding(
      rows.map((r) => r.url),
      data
    );
    const missing = matches.filter(row => row.state === 'Missing').length;
    const duplicates = (data.rows?.length ?? 0) - (matches.length - missing);
    const list = el('div');
    const draw = (offset) => {
      const results = table(
        ['Landing page', 'Match', 'Sessions', 'Key events'],
        matches
          .slice(offset, offset + 50)
          .map((r) => [r.state === 'Matched' ? urlLink(r.url) : r.url, r.state, r.sessions ?? '—', r.events ?? '—']),
        { label: 'Organic Search' }
      );
      list.replaceChildren(results);
      if (offset > 0) list.append(action('Previous results', () => draw(offset - 50)));
      if (offset + 50 < matches.length) list.append(action('More results', () => draw(offset + 50)));
      if (list.isConnected) results.focus();
    };
    draw(0);
    output.replaceChildren(
      el(
        'p',
        {},
        'Organic Search · ' +
          snapshot.property +
          ' · ' +
          snapshot.start +
          ' to ' +
          snapshot.end +
          ' · collected ' +
          snapshot.at +
          '. ' +
          rows.length +
          ' of ' +
          total +
          ' URLs in the current selection. ' +
          (data.rows?.length
            ? data.rows.length + (data.total == null ? '' : ' of ' + data.total) + ' landing rows. '
            : 'GA4 returned no organic landing pages for this period. ') +
          matches.filter(row => row.state === 'Matched').length + ' matched · ' +
          missing + ' missing. ' + (duplicates ? duplicates + ' duplicate rows. ' : '') +
          (data.incomplete || duplicates || rows.length < total ? 'Incomplete selection. ' : '') +
          'Exact host, path and query. Missing is unknown. ' +
          (data.thresholded ? 'Thresholding may apply. ' : '') +
          (data.loss ? 'Grouped rows may hide pages.' : '')
      ),
      list,
      action('Save snapshot in this browser', () => {
        try {
          localStorage.setItem(key, JSON.stringify(snapshot));
          status.textContent = 'Saved locally.';
        } catch {
          status.textContent = 'Storage unavailable.';
        }
      })
    );
  };
  const run = el('button', { class: 'primary' }, 'Read organic landing pages');
  const form = el(
    'form',
    { class: 'stack' },
    el(
      'p',
      {},
      'Enable Google Analytics Data API. Google receives your property ID and date range. Review high-traffic pages first. Scores stay unchanged.'
    ),
    field('Desktop OAuth client', file),
    el(
      'div',
      { class: 'row' },
      action('Check access', check),
      action('Disconnect', async () => {
        try {
          partial = null;
          run.textContent = 'Read organic landing pages';
          await post({ action: 'disconnect' });
          await check();
        } catch (e) {
          status.textContent = e.message;
        }
      })
    ),
    el('div', { class: 'row' }, field('GA4 property ID', property), field('From', start), field('Through', end), field(t('Request limit per run'), budget)),
    status,
    el(
      'div',
      { class: 'row' },
      run, cancel,
      action('Read saved snapshot', async () => {
        try {
          const saved = JSON.parse(localStorage.getItem(key));
          if (!saved) throw Error('No snapshot saved.');
          await display(saved);
        } catch (e) {
          status.textContent = e.message;
        }
      }),
      action('Forget snapshot', () => {
        localStorage.removeItem(key);
        output.replaceChildren();
        status.textContent = 'Removed.';
      })
    ),
    output
  );
  form.onsubmit = async (e) => {
    e.preventDefault();
    if (run.disabled) return;
    const query = { action: 'analytics', property: property.value, start: start.value, end: end.value };
    if (partial && Object.keys(query).some(key => query[key] !== partial[key])) {
      partial = null;
      run.textContent = 'Read organic landing pages';
      status.textContent = 'Settings changed. Start a new GA4 request.';
      return;
    }
    const controls = [...form.elements].filter(control => control !== cancel);
    controls.forEach(control => { control.disabled = true; });
    stopped = cancel.hidden = cancel.disabled = false;
    output.replaceChildren();
    const filters = selection().toString();
    partial ??= { ...query, at: new Date().toISOString(), data: { rows: [] } };
    const { data } = partial;
    let message = '';
    try {
      for (let n = 0; n < budget.valueAsNumber && !stopped && data.rows.length < 20000; n++) {
        if (!form.isConnected || filters !== selection().toString()) {
          stopped = true;
          break;
        }
        status.textContent = 'GA4 · ' + data.rows.length + ' rows · request ' + (n + 1);
        const page = await post({ ...query, offset: data.rows.length });
        const rows = page.rows ?? [];
        if (!Array.isArray(rows) || rows.length > 1000) throw Error('Invalid GA4 response.');
        data.rows.push(...rows);
        data.total = page.total ?? data.total;
        data.thresholded ||= page.thresholded;
        data.loss ||= page.loss;
        data.incomplete = data.total == null ? rows.length === 1000 : data.rows.length < data.total;
        if (rows.length < 1000 || !data.incomplete) break;
      }
    } catch (error) {
      data.incomplete = true;
      message = error.message;
    }
    const resume = data.incomplete && data.rows.length < 20000 && data.rows.length % 1000 === 0;
    try {
      if (!form.isConnected) return;
      if (filters !== selection().toString()) throw Error('Page filters changed. Reload the Analytics data.');
      if (data.rows.length || !message) await display(partial, filters);
      status.textContent = [message, stopped && 'Cancelled.', resume && 'Incomplete. Resume to continue from this offset.'].filter(Boolean).join(' ');
    } catch (error) {
      status.textContent = error.message;
    } finally {
      if (!resume) partial = null;
      run.textContent = resume ? 'Resume GA4' : 'Read organic landing pages';
      cancel.hidden = true;
      controls.forEach(control => { control.disabled = false; });
    }
  };
  form.oninput = event => {
    if (event.target !== budget) {
      partial = null;
      run.textContent = 'Read organic landing pages';
    }
  };
  return form;
}

export function analyticsPanel(endpoint, selection, urlLink) {
  return el(
    'details',
    { class: 'investigation-disclosure' },
    el('summary', {}, 'Google Analytics 4'),
    el('div', { class: 'investigation-disclosure-body stack' }, analytics(endpoint, selection, urlLink))
  );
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

export function disavowEditor() {
  const input = el('textarea', {
    rows: 6,
    maxlength: 100000,
    placeholder: '# Reviewed links\nhttps://spam.example/post\ndomain:example.org',
  });
  const preview = el('div', { class: 'stack', 'aria-live': 'polite' });
  input.oninput = () => preview.replaceChildren();
  return el(
    'div',
    { class: 'stack' },
    el(
      'p',
      {},
      'Removing legitimate backlinks can harm your rankings. Only paste links you have reviewed. Nothing is submitted.'
    ),
    field('One URL, domain: directive or # comment per line', input),
    action('Preview disavow.txt', () => {
      const data = disavow(input.value);
      preview.replaceChildren(el('p', {}, counted(data.urls, 'URL') + ' · ' + counted(data.domains, 'domain')));
      if (data.invalid.length) preview.append(el('p', { role: 'alert' }, 'Rejected lines · ' + data.invalid.join(', ')));
      if (data.overlap.length) preview.append(el('p', {}, 'Also covered by a domain · ' + data.overlap.join(', ')));
      if (!data.urls && !data.domains) {
        preview.append(el('p', {}, 'Add at least one valid URL or domain directive to download.'));
        return;
      }
      preview.append(el('pre', {}, data.text));
      if (!data.invalid.length) preview.append(action('Download disavow.txt', () => download('disavow.txt', data.text)));
    }),
    preview
  );
}

export function backlinkLookup(endpoint, selection, importRows) {
  const input = el('textarea', { rows: 4, placeholder: 'One public URL per line' });
  const status = el('p', { role: 'status' });
  const query = action('Send URLs to Majestic', async () => {
    query.disabled = true;
    try {
      const urls = [...new Set(input.value.trim().split(/\s+/))];
      const data = await post({ action: 'backlinks', urls });
      const csv = [
        'url,backlinks,referringDomains,trustFlow',
        ...data.map((row) => row.map((v) => '"' + String(v ?? '').replaceAll('"', '""') + '"').join(',')),
      ].join('\n');
      importRows(csv);
      status.textContent = 'Review the preview below. Blank cells are unavailable. Import to save these observations.';
    } catch (e) {
      status.textContent = e.message;
    } finally {
      query.disabled = false;
    }
  });
  return el(
    'details',
    {},
    el('summary', {}, 'Backlink metrics'),
    el(
      'p',
      {},
      'Import a CSV from any provider below. Record the provider and scope as the source. Optional Majestic Fresh lookup sends up to 50 URLs and consumes API units.'
    ),
    field('Review public URLs for page-level metrics', input),
    el('div', { class: 'row' }, action('Load first 50 filtered URLs', async () => {
      try {
        input.value = (await selectionRows(endpoint, selection, 50)).rows.map((r) => r.url).join('\n');
      } catch (e) {
        status.textContent = e.message;
      }
    }),
    query),
    status
  );
}

export function looker(audit) {
  const sheet = el('input', { autocomplete: 'off' });
  const score = el('input', { type: 'checkbox' });
  const issues = el('input', { type: 'checkbox' });
  const status = el('p', { role: 'status' });
  const update = async (options) => {
    try {
      const data = await post({ action: 'reporting', audit, ...options });
      sheet.value = data?.sheet ?? '';
      score.checked = !!data?.score;
      issues.checked = !!data?.issues;
      status.textContent = data?.status ?? 'Delivery off.';
    } catch (e) {
      status.textContent = e.message;
    }
  };
  return el(
    'details',
    {},
    el('summary', {}, 'Looker Studio · scheduled delivery'),
    el(
      'p',
      {},
      'After each scheduled crawl, append one row to your Google Sheets tab named Sonjoo. Connect that tab to Looker Studio. Configure the Sheets refresh token on this machine first.'
    ),
    el(
      'p',
      {},
      'Always sent · audit ID, UTC date, scope, measured pages, attempted pages, completion state and scoring version. Additional columns · score, failures, warnings.'
    ),
    field('Destination spreadsheet ID', sheet),
    el('label', {}, score, ' Include comparable score'),
    el('label', {}, issues, ' Include issue counts'),
    el(
      'div',
      { class: 'row' },
      action('Check delivery', () => update({})),
      action('Authorize scheduled uploads', () => {
        if (confirm('Send these fields after every scheduled crawl to ' + sheet.value + '?'))
          update({ authorize: true, sheet: sheet.value, score: score.checked, issues: issues.checked });
      }),
      action('Stop uploads', () => update({ disable: true }))
    ),
    status
  );
}

export function rankHistory(url) {
  const host = new URL(url).hostname;
  const key = 'sonjoo.rank.' + host;
  const word = el('input', { maxlength: 180, dir: 'auto' });
  const location = el('input', { maxlength: 120, placeholder: 'City or country' });
  const device = el('select', {}, new Option('Mobile', 'mobile'), new Option('Desktop', 'desktop'));
  const history = el('div', { class: 'stack' });
  const status = el('p', { role: 'status' });
  const read = () => JSON.parse(localStorage.getItem(key) || '[]');
  const current = () => ({ keyword: word.value.trim(), location: location.value.trim(), device: device.value });
  const display = () => {
    try {
      const filter = current();
      const rows = read().filter((r) => Object.entries(filter).every(([k, v]) => !v || r[k] === v));
      history.replaceChildren(
        table(
          ['Google · SerpApi', t('Search'), 'Location', 'Rank', t('Change'), 'Landing URL'],
          rows.map((r, i) => {
            const previous = rows.slice(i + 1).find((p) => p.keyword === r.keyword && p.location === r.location);
            const change = r.position && previous?.position ? previous.position - r.position : null;
            return [
              r.time || r.at,
              r.keyword,
              r.location,
              r.position ?? (r.outside ? 'Outside first ' + r.outside : t('Unavailable')),
              change == null ? '—' : change > 0 ? '↑ ' + change : change < 0 ? '↓ ' + -change : '0',
              r.landing ?? r.error ?? '—',
            ];
          }),
          { label: 'Rank history' }
        )
      );
    } catch {
      status.textContent = 'Browser history unavailable.';
    }
  };
  const measure = action('Check Google rank', async () => {
    const params = current();
    if (!params.keyword || !params.location) {
      status.textContent = 'Enter a keyword and a city or country.';
      return;
    }
    measure.disabled = true;
    status.textContent = 'Checking…';
    let value;
    try {
      value = await post({ action: 'rank', url: new URL(url).origin, ...params });
    } catch (e) {
      value = { error: e.message };
    }
    try {
      const records = [{ ...params, ...value, at: new Date().toISOString() }, ...read()].slice(0, 200);
      localStorage.setItem(key, JSON.stringify(records));
      display();
      status.textContent = value.error ?? 'Recorded.';
    } catch {
      status.textContent = 'History could not be saved.';
    } finally {
      measure.disabled = false;
    }
  });
  const root = el(
    'details',
    {},
    el('summary', {}, t('Google rank history')),
    el(
      'p',
      {},
      'Send keyword, location and device to SerpApi. One paid lookup checks the first organic results page for ' +
        host +
        '. Latest 200 observations stay in this browser.'
    ),
    el(
      'div',
      { class: 'row', oninput: display },
      field('Keyword', word),
      field('Location', location),
      field('Device', device),
      measure,
      action('Clear site history', () => {
        if (confirm('Clear rank history for ' + host + '?')) {
          localStorage.removeItem(key);
          display();
        }
      })
    ),
    status,
    history
  );
  root.ontoggle = () => {
    if (root.open) display();
  };
  return root;
}
