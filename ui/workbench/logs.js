import { api, el, pageHeader } from './core.js';

function logRequest(body) {
  return api('/api/logs', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}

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
  } }, el('h2', {}, 'Access logs'),
  el('p', { class: 'muted' }, 'Place local files in the log-input folder under your Sonjoo home (normally ~/.sonjoo/log-input). Enter one filename per line in import order.'),
  field('Access log filenames', files),
  el('details', {}, el('summary', {}, 'Log format and resource limits'), el('div', { class: 'log-options' }, options)),
  el('div', { class: 'row' }, start));
  const optionsByPage = {
    Overview: ['day', 'key', 'frequency'], Crawlers: ['bot', 'key', 'frequency'], URLs: ['url', 'most', 'frequency'],
    'Response Codes': ['status', 'most', 'responses'], 'Crawl Budget': ['url', 'most', 'budget'],
    Performance: ['url', 'duration', 'cost'],
  };
  const activity = crawlerActivity(project, field);
  const evidence = evidenceViews(project, field, (row, query) => {
    show('URLs', false);
    activity.drill(row, query);
  });
  const panels = el('div', { class: 'row', role: 'group', 'aria-label': 'Log views' },
    [...Object.keys(optionsByPage), 'Coverage', 'Data Import'].map(label =>
      el('button', { type: 'button', onclick: () => show(label) }, label)));
  main.replaceChildren(pageHeader({ title: 'Log File Analyser',
    description: 'Explore recorded requests and compare them with local URL inventories.' }),
    el('section', { class: 'panel stack log-panel' },
      el('div', { class: 'row log-project' }, field('Project', project), status, remove, stop), output, panels),
    form, evidence.form, evidence.coverage, activity.form);
  function show(label, load = true) {
    for (const button of panels.children) {
      const selected = button.textContent === label;
      button.setAttribute('aria-pressed', String(selected));
      button.classList.toggle('primary', selected);
    }
    form.hidden = evidence.form.hidden = label !== 'Data Import';
    evidence.coverage.hidden = label !== 'Coverage';
    activity.form.hidden = !optionsByPage[label];
    activity.clear();
    if (!activity.form.hidden) activity.open(label, ...optionsByPage[label], load);
  }
  show('Data Import');
  project.addEventListener('input', () => {
    output.replaceChildren();
    show('Data Import');
  });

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
    activity.clear();
    evidence.update();
    cancelling = false;
    for (const control of [start, status, project, files, remove]) control.disabled = true;
    output.replaceChildren('Checking project…');
    try {
      let body = request;
      for (;;) {
        const result = await logRequest(body);
        if (result.state !== 'running') {
          output.replaceChildren(el('h2', {}, `${request.project} · ${result.state}`));
          if (result.state === 'deleted') {
            show('Data Import');
            evidence.reset();
            break;
          }
          evidence.update(result.datasets);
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
  const title = el('h2', {});
  const form = el('form', { class: 'panel stack log-panel', onsubmit: event => {
    event.preventDefault();
    load();
  } }, title,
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
    output.replaceChildren();
    form.reset();
  });
  form.addEventListener('input', event => {
    if (!output.contains(event.target)) output.replaceChildren();
  });
  let view = 'frequency';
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
      const data = await logRequest({ project: project.value, action: 'crawlers', query });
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
      const chart = activityChart(data, view, key => load(undefined, key));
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
        }[view];
        table.replaceChildren(el('thead', {}, el('tr', {},
          [groups[data.group], 'Events', 'First / last (UTC)', ...headers].map(name => el('th', { scope: 'col' }, name)))),
          el('tbody', {}, data.rows.map(row => el('tr', {}, el('td', { class: 'lib-primary-cell' }, label(row)),
            el('td', {}, row.events.toLocaleString()), el('td', {}, row.first, el('br'), row.last),
            cells(row).map(value => el('td', {}, value))))));
      }
      renderTable();
      const download = exportPage(data, 'crawler-activity.json');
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
        chart, requestsFor && el('div', { class: 'row' }, action('Back to groups', () => load())),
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
  function drill(row, query) {
    form.reset();
    group.value = 'event';
    url.value = row.url;
    variant.value = row.variant;
    bot.value = query.bot ?? '';
    botsOnly.checked = query.botsOnly;
    source.value = query.source ?? '';
    from.value = query.from?.slice(0, -1) ?? '';
    until.value = query.until?.slice(0, -1) ?? '';
    view = 'frequency';
    load();
  }
  function open(label, by, order, mode, run) {
    title.textContent = label;
    group.value = by;
    sort.value = order;
    view = mode;
    if (run && project.value && form.reportValidity()) load();
  }
  return { form, drill, open, clear: () => output.replaceChildren() };
}

function activityChart(data, view, drill) {
  if (!data.rows.length) return el('p', {}, 'No matching requests for these filters.');
  if (data.group === 'event') return null;
  const [label, value] = {
    frequency: ['Requests', row => row.events],
    responses: ['HTTP responses', row => row.events],
    budget: ['Repeat visits', row => row.repeatedRequests],
    cost: data.scope.sort === 'bytes' ? ['Mean bytes', row => row.bytes.average] :
      ['Mean duration (µs)', row => row.durationUs.average],
  }[view];
  const rows = data.rows.slice(0, 10);
  const max = Math.max(1, ...rows.map(value));
  return el('figure', { class: 'log-chart' },
    el('figcaption', { class: 'label' }, label + ' · first ' + rows.length + ' on this page'),
    rows.map(row => el('button', { type: 'button', onclick: () => drill(row.key) },
      el('span', {}, row.detail ?? row.key),
      el('meter', { min: 0, max, value: value(row) ?? 0, 'aria-hidden': 'true' }),
      el('strong', {}, value(row)?.toLocaleString() ?? 'Unavailable'))));
}

function exportPage(data, filename) {
  return el('button', { type: 'button', onclick: () => {
    const json = JSON.stringify(data, (key, value) => key === 'detail' || key === 'destinationDetail' ? undefined : value, 2);
    const href = URL.createObjectURL(new Blob([json], { type: 'application/json' }));
    el('a', { href, download: filename }).click();
    setTimeout(() => URL.revokeObjectURL(href), 1000);
  } }, 'Export redacted page');
}

function evidenceViews(project, field, drill) {
  const name = el('input', { required: true, maxlength: 64, pattern: '[a-z0-9_\\-]+', placeholder: 'sitemap' });
  const kind = el('select', {}, ['URL list', 'CSV', 'Website Audit'].map(label => el('option', {}, label)));
  const file = el('input', { required: true, placeholder: 'inventory.csv' });
  const date = el('input', { required: true, type: 'date' });
  const dateField = field('Observation date', date);
  const inputField = field('Inbox filename', file);
  const message = el('div', { 'aria-live': 'polite' });
  const saved = el('div', { class: 'stack' });
  const add = el('button', { type: 'submit', class: 'button primary' }, 'Save dataset');
  function chooseKind() {
    const audit = kind.value === 'Website Audit';
    date.disabled = dateField.hidden = audit;
    inputField.firstChild.textContent = audit ? 'Saved audit ID' : 'Inbox filename';
    file.placeholder = audit ? 'YYYY-MM-DD-…' : kind.value === 'CSV' ? 'inventory.csv' : 'urls.txt';
    file.value = '';
  }
  kind.onchange = chooseKind;
  const form = el('form', { class: 'panel stack log-panel', onsubmit: event => {
    event.preventDefault();
    const dataset = { name: name.value };
    if (kind.value === 'Website Audit') dataset.audit = file.value.trim();
    else Object.assign(dataset, { file: file.value.trim(), csv: kind.value === 'CSV', date: date.value });
    change('dataset', dataset);
  } }, el('h2', {}, 'URL datasets'),
  el('p', { class: 'muted' }, 'Use a file in log-input with one URL per line or a CSV with a URL column. A saved audit provides a read-only inventory snapshot.'),
  el('div', { class: 'log-options' }, field('Dataset name', name), field('Input type', kind), inputField, dateField),
  el('div', { class: 'row' }, add), message, saved);

  const dataset = el('select', { required: true });
  const compare = el('select');
  const filter = el('select', {}, el('option', { value: '' }, 'All URLs'),
    Object.entries({ observed: 'Observed', unobserved: 'Not observed', 'log-only': 'Log only', orphan: 'Potential orphans',
      ambiguous: 'Ambiguous', unresolved: 'Unresolved', 'previous-only': 'Previous period only',
      added: 'New since previous period', removed: 'Absent since previous period' })
      .map(([value, label]) => el('option', { value }, label)));
  const controls = { dataset, compare, filter, bot: el('input', { maxlength: 64 }), source: el('input', { type: 'number', min: 1 }) };
  const timeFields = ['From', 'Until (exclusive)', 'Previous from', 'Previous until (exclusive)'].map((label, i) => {
    const input = el('input', { type: 'datetime-local', step: 1 });
    controls[['from', 'until', 'previousFrom', 'previousUntil'][i]] = input;
    return field(label + ' · UTC', input);
  });
  const bots = el('input', { type: 'checkbox' });
  const reveal = el('input', { type: 'checkbox' });
  const output = el('div', { class: 'stack', 'aria-live': 'polite' });
  const submit = el('button', { type: 'submit', class: 'button primary' }, 'Compare coverage');
  const coverage = el('form', { class: 'panel stack log-panel', onsubmit: event => {
    event.preventDefault();
    load();
  }, oninput: () => output.replaceChildren() }, el('h2', {}, 'Coverage'),
  el('p', { class: 'muted' }, 'Save a URL dataset in Data Import, or check project status to load saved datasets. Compare the host, path and exact query across selected periods.'),
  el('div', { class: 'log-options' }, field('Primary dataset', dataset), field('Compare with', compare), field('Coverage filter', filter),
    field('Crawler', controls.bot), field('Source file number', controls.source), timeFields),
  el('label', {}, bots, ' Only recognized crawler claims'),
  el('label', {}, reveal, ' Show private paths and imported columns on this device'),
  el('div', { class: 'row' }, submit), output);

  function update(items = []) {
    output.replaceChildren();
    dataset.replaceChildren(el('option', { value: '' }, 'Select a dataset'));
    compare.replaceChildren(el('option', { value: '' }, 'None'));
    saved.replaceChildren();
    for (const d of items) {
      for (const select of [dataset, compare]) select.append(el('option', { value: d.name }, d.name));
      saved.append(el('div', { class: 'row' },
        el('span', {}, [d.name, d.kind, d.observed, d.urls + ' URLs', d.duplicates + ' duplicates', d.ambiguous + ' ambiguous', d.invalid + ' invalid'].join(' · ')),
        el('button', { type: 'button', onclick: () => {
          if (window.confirm('Remove ' + d.name + ' from this project?')) change('removeDataset', { name: d.name });
        } }, 'Remove ' + d.name)));
    }
    if (items.length) dataset.value = items[0].name;
  }
  function reset() {
    form.reset();
    coverage.reset();
    chooseKind();
    message.replaceChildren();
    update();
  }
  project.addEventListener('input', reset);
  async function change(action, data) {
    if (!project.reportValidity() || project.disabled || add.disabled) return;
    const pending = el('p', {}, 'Updating datasets…');
    message.replaceChildren(pending);
    add.disabled = true;
    try {
      const current = project.value;
      await logRequest({ project: current, action, dataset: data, confirm: action === 'removeDataset' });
      const result = await logRequest({ project: current, action: 'status' });
      if (!pending.isConnected) return;
      update(result.datasets);
      if (action === 'dataset') dataset.value = data.name;
      message.textContent = data.name + (action === 'dataset' ? ' saved' : ' removed');
    } catch (error) {
      if (pending.isConnected) message.textContent = error.message;
    } finally { add.disabled = false; }
  }

  async function load(after) {
    if (!project.reportValidity() || project.disabled) return;
    const query = { after, reveal: reveal.checked, botsOnly: bots.checked };
    for (const [k, input] of Object.entries(controls)) {
      if (input.value.trim()) query[k] = input.type === 'number' ? Number(input.value) :
        input.type === 'datetime-local' ? input.value + 'Z' : input.value.trim();
    }
    const pending = el('p', {}, 'Comparing…');
    output.replaceChildren(pending);
    submit.disabled = true;
    try {
      const data = await logRequest({ project: project.value, action: 'coverage', coverage: query });
      if (!pending.isConnected) return;
      const evidence = (row, key) => {
        if (!row[key]) return '—';
        const values = row[key].audit ?? row.detail?.[key] ?? {};
        return ['Row ' + row[key].row, ...Object.entries(values).map(([k, v]) => el('div', {}, k + ' · ' + (v ?? 'Unknown')))];
      };
      const table = el('table', { class: 'lib-table' },
        el('thead', {}, el('tr', {}, ['URL / variant', 'Coverage', 'Requests', 'Previous', data.dataset.name, data.comparison?.name ?? 'Comparison']
          .map(label => el('th', { scope: 'col' }, label)))),
        el('tbody', {}, data.rows.map(row => el('tr', {},
          el('td', { class: 'lib-primary-cell' }, row.detail?.path ?? row.url, el('div', {}, row.variant)),
          el('td', {}, row.state, row.orphanCandidate && el('div', {}, 'Potential orphan')),
          el('td', {}, row.events && row.variant !== 'unknown' ?
            el('button', { type: 'button', onclick: () => drill(row, query) }, row.events + ' requests') : String(row.events)),
          el('td', {}, row.previous ?? '—'), el('td', {}, evidence(row, 'primary')), el('td', {}, evidence(row, 'comparison'))))));
      output.replaceChildren(el('p', {}, [data.dataset, data.comparison].filter(Boolean).map(d => d.name + ' · ' + d.observed).join(' / ')),
        el('p', {}, Object.entries(data.counts).map(([k, n]) => k + ' · ' + n).join(' / ')),
        el('p', { class: 'muted' }, data.matching + ' ' + data.advisory),
        el('div', { class: 'table-scroll', tabindex: 0, role: 'region', 'aria-label': 'Coverage results' }, table),
        el('div', { class: 'row' }, exportPage(data, 'log-coverage.json'), data.next &&
          el('button', { type: 'button', onclick: () => load(data.next) }, 'Next URLs')));
    } catch (error) {
      if (pending.isConnected) output.replaceChildren(el('p', { role: 'alert' }, error.message));
    } finally { submit.disabled = false; }
  }
  reset();
  return { form, coverage, update, reset };
}
