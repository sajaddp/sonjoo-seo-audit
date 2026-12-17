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
  const group = el('select', {}, ...['bot', 'ip', 'url'].map((value, i) =>
    el('option', { value }, ['Crawler', 'IP address', 'URL'][i])));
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
  el('div', { class: 'log-options' }, field('Group by', group), field('Crawler name', bot),
    field('IP identifier', client), field('Current range check', identity), field('HTTP status', status)),
  el('label', {}, verify, ' Allow downloading official IP lists from Google, Bing and OpenAI'),
  el('label', {}, reveal, ' Show private IP addresses or request paths on this device'),
  el('div', { class: 'row' }, submit), output);
  project.addEventListener('input', () => {
    form.hidden = false;
    output.replaceChildren();
    verify.checked = reveal.checked = false;
  });
  form.addEventListener('input', () => output.replaceChildren());

  async function load(after) {
    if (!project.reportValidity() || project.disabled) return;
    const query = { group: group.value, verify: verify.checked, reveal: reveal.checked, after };
    if (bot.value.trim()) query.bot = bot.value.trim();
    if (client.value.trim()) query.client = client.value.trim();
    if (identity.value) query.identity = identity.value;
    if (status.value) query.status = Number(status.value);
    const pending = el('p', {}, 'Reading activity…');
    output.replaceChildren(pending);
    submit.disabled = true;
    try {
      const data = await api('/api/logs', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ project: project.value, action: 'crawlers', query }) });
      if (!pending.isConnected) return;
      const counts = values => Object.entries(values).map(([k, v]) => k + ' · ' + v.toLocaleString()).join(', ');
      const header = [group.selectedOptions[0].text, 'Events', 'First / last (UTC)', 'HTTP outcomes', 'Current range check', 'Address source'];
      const table = el('table', { class: 'lib-table' },
        el('thead', {}, el('tr', {}, header.map(name => el('th', { scope: 'col' }, name)))),
        el('tbody', {}, data.rows.map(row => {
          const key = query.group === 'url' ? row.key : el('button', { type: 'button', onclick: () => {
            if (query.group === 'bot') { bot.value = row.key; group.value = 'ip'; }
            else { client.value = row.key; group.value = 'url'; }
            load();
          } }, row.key);
          return el('tr', {}, el('td', {}, key, row.detail && el('div', {}, row.detail)),
            el('td', {}, row.events.toLocaleString()), el('td', {}, row.first, el('br'), row.last),
            el('td', {}, counts(row.outcomes)), el('td', {}, counts(row.identities)), el('td', {}, counts(row.addressSources)));
        })));
      const download = el('button', { type: 'button', onclick: () => {
        const json = JSON.stringify(data, (key, value) => key === 'detail' ? undefined : value, 2);
        const href = URL.createObjectURL(new Blob([json], { type: 'application/json' }));
        el('a', { href, download: 'crawler-activity.json' }).click();
        setTimeout(() => URL.revokeObjectURL(href), 1000);
      } }, 'Export redacted page');
      output.replaceChildren(el('p', {}, data.matched.toLocaleString() + ' matching events · Import ' + data.importState),
        el('div', { class: 'table-scroll', tabindex: 0, role: 'region', 'aria-label': 'Crawler activity results' }, table),
        el('p', { class: 'muted' }, 'Checked ' + data.verification.checkedAt),
        ...data.verification.feeds.map(feed => el('p', { class: 'muted' }, [feed.source, feed.state, feed.fetchedAt].filter(Boolean).join(' · '))),
        el('div', { class: 'row' }, download, data.next && el('button', { type: 'button', onclick: () => load(data.next) }, 'Next groups')));
    } catch (error) {
      if (pending.isConnected) output.replaceChildren(el('p', { role: 'alert' }, error.message));
    } finally {
      submit.disabled = false;
    }
  }
  return form;
}
