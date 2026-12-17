import { api, el, pageHeader } from './core.js';

export function renderLogs(main) {
  const field = (title, control) => el('label', { class: 'field' }, el('span', { class: 'label' }, title), control);
  const project = el('input', { required: true, maxlength: 64, pattern: '[a-z0-9_\\-]+', placeholder: 'example-site' });
  const files = el('textarea', { rows: 3, placeholder: 'access.log.1.gz\naccess.log', spellcheck: false });
  const options = [
    ['host', 'Fallback host', ''], ['fields', 'Field mapping', 'auto'], ['stream', 'Stream', 'default'],
    ['trustedProxies', 'Trusted proxy CIDRs (comma-separated)', ''],
    ['maxEvents', 'Project event limit', 1000000], ['storageMib', 'Database limit (MiB)', 1024],
    ['inputMib', 'Decoded input limit (MiB)', 1024], ['cacheMib', 'SQLite cache (MiB)', 4],
    ['seconds', 'Time limit (seconds)', 3600],
  ].map(([name, label, value]) => field(label, el('input', { name, value,
    ...(typeof value === 'number' ? { type: 'number', min: 1, required: true } : {}) })));
  const start = el('button', { type: 'submit', class: 'button primary' }, 'Import logs');
  const status = el('button', { type: 'button', class: 'button', onclick: () => run('status') }, 'Check status');
  const stop = el('button', { type: 'button', class: 'button', hidden: true, onclick: () => {
    cancelling = true;
    stop.disabled = true;
  } }, 'Cancel import');
  const remove = el('button', { type: 'button', class: 'button danger', onclick: () => {
    if (project.reportValidity() && window.confirm(`Delete log project ${project.value}? Source files will remain on disk.`)) run('delete');
  } }, 'Delete project');
  const output = el('section', { class: 'stack', 'aria-live': 'polite' });
  const form = el('form', { class: 'panel stack log-panel', onsubmit: (event) => {
    event.preventDefault();
    run('import');
  } }, field('Project', project),
  el('p', { class: 'muted' }, 'Place local files in the log-input folder under your Sonjoo home (normally ~/.sonjoo/log-input). Enter one filename per line in import order.'),
  field('Access log filenames', files),
  el('details', {}, el('summary', {}, 'Log format and resource limits'), el('div', { class: 'log-options' }, options)),
  el('div', { class: 'row' }, start, status, stop, remove), output);
  const activity = crawlerActivity(project, field);
  main.replaceChildren(pageHeader({ title: 'Log File Analyser',
    description: 'Import Apache or Nginx logs, including gzip rotations. Retry the same files to skip completed imports.' }), form, activity);

  let cancelling = false;
  async function run(action) {
    if (!project.reportValidity()) return;
    const request = { project: project.value, action };
    if (action === 'import') {
      request.files = files.value.split('\n').map(s => s.trim()).filter(Boolean);
      request.options = {};
      for (const [key, value] of new FormData(form)) {
        if (key === 'trustedProxies') request.options[key] = value.split(',').map(s => s.trim()).filter(Boolean);
        else if (value) request.options[key] = form.elements[key].type === 'number' ? Number(value) : value;
      }
    }
    if (action === 'delete') request.confirm = true;
    activity.hidden = action === 'delete';
    activity.querySelector('[aria-live]').replaceChildren();
    cancelling = false;
    for (const control of [start, status, project, files, remove]) control.disabled = true;
    output.replaceChildren('Checking project…');
    try {
      let body = request;
      for (;;) {
        const result = await api('/api/logs', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
        if (result.state !== 'running') {
          output.replaceChildren(el('h2', {}, `${request.project} · ${result.state}`));
          if (result.state === 'deleted') break;
          activity.hidden = false;
          if (result.reason) output.append(el('p', { role: 'alert' }, `File ${result.stoppedAtFile} · ${result.reason}`));
          output.append(el('p', {}, `${result.events.toLocaleString()} saved events · ${result.sources} files · ${result.storageBytes.toLocaleString()} bytes on disk`),
            el('p', {}, `${result.malformed} malformed · ${result.possibleOverlaps} possible overlaps retained · ${result.duplicateFiles ?? 0} duplicates skipped this time`));
          if (result.first) output.append(el('p', {}, `${result.first} – ${result.last}`));
          output.append(el('p', { class: 'muted' }, 'Missing fields · ', Object.entries(result.missing).map(([k, v]) => `${k} ${v}`).join(' · ')));
          break;
        }
        stop.hidden = false;
        const p = result.progress;
        output.textContent = p ? `File ${p.file} of ${p.files} · ${p.decodedBytes.toLocaleString()} decoded bytes · ${p.events.toLocaleString()} events so far` : 'Starting import…';
        await new Promise(resolve => setTimeout(resolve, 500));
        body = { project: request.project, action: cancelling ? 'cancel' : 'status' };
      }
    } catch (error) {
      output.replaceChildren(el('p', { role: 'alert' }, error.message));
    } finally {
      stop.hidden = true;
      for (const control of [start, status, project, files, remove, stop]) control.disabled = false;
    }
  }
}

function crawlerActivity(project, field) {
  const select = options => el('select', {}, Object.entries(options).map(([value, name]) => el('option', { value }, name)));
  const groups = { bot: 'Crawler', ip: 'IP address', url: 'URL path', directory: 'Directory',
    day: 'Day (UTC)', hour: 'Hour (UTC)', status: 'Status code', source: 'Source file', event: 'Request' };
  const group = select(groups);
  const sort = select({ key: 'Group key', most: 'Most requests', least: 'Fewest requests',
    bytes: 'Largest average response', duration: 'Slowest average request' });
  const outcome = select({ '': 'All outcomes', client: '4xx', server: '5xx', permanent: 'Permanent redirect',
    temporary: 'Temporary redirect', missing: 'Missing status', other: 'Other responses' });
  const from = el('input', { type: 'datetime-local', step: 1 });
  const until = el('input', { type: 'datetime-local', step: 1 });
  const source = el('input', { type: 'number', min: 1, placeholder: 'All files' });
  const botsOnly = el('input', { type: 'checkbox' });
  const url = el('input', { placeholder: 'url-…', maxlength: 64 });
  const variant = el('input', { placeholder: 'All variants', maxlength: 24 });
  const observation = select({ '': 'No comparison', browser: 'Browser', audit: 'Website Audit' });
  const observedAt = el('input', { type: 'datetime-local', step: 1 });
  const observedStatus = el('input', { type: 'number', min: 100, max: 599 });
  const noindex = el('input', { type: 'checkbox' });
  const comparison = el('details', {}, el('summary', {}, 'Compare a recorded URL with a separate observation'),
    el('p', { class: 'muted' }, 'Use a URL key and optional variant from a request. Enter the independently recorded time and status.'),
    el('div', { class: 'log-options' }, field('URL key', url), field('Variant key', variant), field('Observation source', observation),
      field('Observed at (UTC)', observedAt), field('Observed status', observedStatus)),
    el('label', {}, noindex, ' Website Audit recorded noindex'));
  const bot = el('input', { placeholder: 'All crawlers', maxlength: 64 });
  const client = el('input', { placeholder: 'All addresses', maxlength: 64 });
  const identity = el('select', {}, el('option', { value: '' }, 'All results'),
    ...['verified', 'contradicted', 'unverified', 'unknown'].map(value => el('option', { value }, value)));
  const status = el('input', { type: 'number', min: 100, max: 599, placeholder: 'All codes' });
  const verify = el('input', { type: 'checkbox' });
  const reveal = el('input', { type: 'checkbox' });
  const output = el('div', { class: 'stack', 'aria-live': 'polite' });
  const submit = el('button', { type: 'submit', class: 'button primary' }, 'View activity');
  const form = el('form', { class: 'panel stack log-panel', onsubmit: event => {
    event.preventDefault();
    load();
  } }, el('h2', {}, 'Crawler activity'),
  el('p', { class: 'muted' }, 'A user agent is a claim. Range checks describe current IP ownership and cannot prove who made an earlier request.'),
  el('div', { class: 'log-options' }, field('Group by', group), field('Sort by', sort),
    field('From (UTC)', from), field('Until (UTC, exclusive)', until), field('Crawler name', bot),
    field('IP identifier', client), field('Current range check', identity), field('HTTP status', status),
    field('Outcome', outcome), field('Source number', source)),
  comparison,
  el('label', {}, botsOnly, ' Recognized crawlers only'),
  el('label', {}, verify, ' Allow downloading official IP lists from Google, Bing and OpenAI'),
  el('label', {}, reveal, ' Show private IP addresses, request paths, destinations and filenames on this device'),
  el('div', { class: 'row' }, submit), output);
  project.addEventListener('input', () => {
    form.hidden = false;
    output.replaceChildren();
    form.reset();
  });
  form.addEventListener('input', event => {
    if (!output.contains(event.target)) output.replaceChildren();
  });
  const view = select({ frequency: 'Frequency', responses: 'HTTP outcomes', budget: 'Crawl budget', cost: 'Performance' });
  view.setAttribute('aria-label', 'Analysis');
  const counts = values => Object.entries(values).map(([k, v]) => k + ' · ' + v.toLocaleString()).join(', ');
  const metric = m => m.samples ? [m.average.toLocaleString(), el('br'),
    el('small', {}, m.min.toLocaleString() + ' – ' + m.max.toLocaleString() + ' · ' + m.samples + ' samples')] : 'Unavailable';

  async function load(after, requestsFor) {
    if (!project.reportValidity() || project.disabled) return;
    const query = { group: group.value, sort: sort.value, verify: verify.checked, reveal: reveal.checked,
      botsOnly: botsOnly.checked, after, requestsFor, noindex: noindex.checked };
    for (const [key, input] of Object.entries({ bot, client, identity, status, outcome, from, until,
      source, url, variant, observation, observedAt, observedStatus })) {
      if (!input.value.trim()) continue;
      if (input.type === 'number') query[key] = Number(input.value);
      else if (input.type === 'datetime-local') query[key] = input.value + 'Z';
      else query[key] = input.value.trim();
    }
    const pending = el('p', {}, 'Reading activity…');
    output.replaceChildren(pending);
    submit.disabled = true;
    try {
      const data = await api('/api/logs', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ project: project.value, action: 'crawlers', query }) });
      if (!pending.isConnected) return;
      const info = data.overview;
      const table = el('table', { class: 'lib-table' });
      const action = (name, onclick) => el('button', { type: 'button', onclick }, name);
      const label = row => {
        if (data.group === 'event') {
          return [`File ${row.source} · line ${row.line} · ${row.bot}`, el('br'), row.url,
            el('div', {}, 'Variant · ' + (row.variant ?? 'Unknown')),
            row.detail && el('div', {}, row.detail),
            row.destination && el('div', {}, 'Location · ' + (row.destinationDetail ?? row.destination)),
            action('Use URL', () => {
              url.value = row.url;
              variant.value = row.variant ?? '';
              comparison.open = true;
              output.replaceChildren();
              observation.focus();
            })];
        }
        let key = row.key;
        if (data.group === 'bot' || data.group === 'ip') {
          key = action(row.key, () => {
            if (data.group === 'bot') { bot.value = row.key; group.value = 'ip'; }
            else { client.value = row.key; group.value = 'url'; }
            load();
          });
        }
        return [key, row.detail && el('div', {}, row.detail),
          el('div', {}, action('Requests', () => load(undefined, row.key)))];
      };
      function renderTable() {
        const [headers, cells] = {
          frequency: [['Distinct URLs', 'HTTP outcomes', 'Current range check', 'Address source'],
            row => [row.distinctUrls ?? 'Unknown', counts(row.outcomes), counts(row.identities), counts(row.addressSources)]],
          responses: [['HTTP outcomes', 'Permanent', 'Temporary', '4xx', '5xx'],
            row => [counts(row.outcomes), row.permanentRedirects, row.temporaryRedirects, row.clientErrors, row.serverErrors]],
          budget: [['Paths', 'Repeat visits', 'With query', 'Query variants', 'Redirects', 'Errors'],
            row => [row.distinctPaths, row.repeatedRequests, row.parameterRequests, row.parameterVariants,
              row.permanentRedirects + row.temporaryRedirects, row.clientErrors + row.serverErrors]],
          cost: [['Mean bytes', '≥ 1 MiB', 'Mean duration (µs)', '≥ 1 second', 'Source fields'],
            row => [metric(row.bytes), row.bytes.atOrAbove, metric(row.durationUs), row.durationUs.atOrAbove,
              row.timeField || row.byteField ? [row.byteField, row.timeField].filter(Boolean).join(' · ') :
                ['source', 'event'].includes(data.group) ? 'Unavailable' : 'See requests']],
        }[view.value];
        table.replaceChildren(el('thead', {}, el('tr', {},
          [groups[data.group], 'Events', 'First / last (UTC)', ...headers].map(name => el('th', { scope: 'col' }, name)))),
          el('tbody', {}, data.rows.map(row => el('tr', {}, el('td', { class: 'lib-primary-cell' }, label(row)),
            el('td', {}, row.events.toLocaleString()), el('td', {}, row.first, el('br'), row.last),
            cells(row).map(value => el('td', {}, value))))));
      }
      view.onchange = renderTable;
      renderTable();
      const download = el('button', { type: 'button', onclick: () => {
        const json = JSON.stringify(data, (key, value) => key === 'detail' || key === 'destinationDetail' ? undefined : value, 2);
        const href = URL.createObjectURL(new Blob([json], { type: 'application/json' }));
        el('a', { href, download: 'crawler-activity.json' }).click();
        setTimeout(() => URL.revokeObjectURL(href), 1000);
      } }, 'Export redacted page');
      output.replaceChildren(el('p', {}, data.matched.toLocaleString() + ' matching events · Import ' + data.importState),
        el('p', {}, `${info.botEvents} crawler claims · ${info.distinctUrls ?? 'Unknown'} distinct URLs · ${info.distinctPaths} paths · ${info.sources} source files`),
        info.events > 0 && el('p', {}, info.first + ' — ' + info.last + ' · ' + counts(info.crawlers)),
        el('p', {}, `${info.observedDays} observed days · ${info.daysWithoutObservations ?? 'Unknown'} days without matching records. Log coverage may be incomplete.`),
        info.firstMissingRanges.length > 0 && el('p', { class: 'muted' }, 'First gaps (UTC) · ' +
          info.firstMissingRanges.map(gap => gap.first === gap.last ? gap.first : gap.first + ' – ' + gap.last).join(', ')),
        info.unknownVariants > 0 && el('p', {}, `Query information unavailable for ${info.unknownVariants} requests. Repeat and variant counts cover known URLs only.`),
        data.observation && el('p', {}, `${data.observation.source} · ${data.observation.at} · HTTP ${data.observation.status} · ${data.observation.scope} comparison` +
          ` · ${data.observation.sameStatus} same · ${data.observation.differentStatus} different` +
          (data.observation.reportedNoindex ? ' · noindex reported separately' : '')),
        el('p', { class: 'muted' }, data.advisory),
        el('div', { class: 'row' }, field('Analysis', view), requestsFor && action('Back to groups', () => load())),
        el('div', { class: 'table-scroll', tabindex: 0, role: 'region', 'aria-label': 'Crawler activity results' }, table),
        el('p', { class: 'muted' }, 'Checked ' + data.verification.checkedAt),
        ...data.verification.feeds.map(feed => el('p', { class: 'muted' }, [feed.source, feed.state, feed.fetchedAt].filter(Boolean).join(' · '))),
        el('div', { class: 'row' }, download, data.next && el('button', { type: 'button', onclick: () => load(data.next, requestsFor) }, 'Next groups')));
    } catch (error) {
      if (pending.isConnected) output.replaceChildren(el('p', { role: 'alert' }, error.message));
    } finally {
      submit.disabled = false;
    }
  }
  return form;
}
