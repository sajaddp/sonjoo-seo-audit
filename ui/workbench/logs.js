import { api, el, pageHeader } from './core.js';

export function renderLogs(main) {
  const field = (title, control) => el('label', { class: 'field' }, el('span', { class: 'label' }, title), control);
  const project = el('input', { required: true, maxlength: 64, pattern: '[a-z0-9_\\-]+', placeholder: 'example-site' });
  const files = el('textarea', { rows: 3, placeholder: 'access.log.1.gz\naccess.log', spellcheck: false });
  const options = [
    ['host', 'Fallback host', ''], ['fields', 'Field mapping', 'auto'], ['stream', 'Stream', 'default'],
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
  main.replaceChildren(pageHeader({ title: 'Log File Analyser',
    description: 'Import Apache or Nginx logs, including gzip rotations. Retry the same files to skip completed imports.' }), form);

  let cancelling = false;
  async function run(action) {
    if (!project.reportValidity()) return;
    const request = { project: project.value, action };
    if (action === 'import') {
      request.files = files.value.split('\n').map(s => s.trim()).filter(Boolean);
      request.options = {};
      for (const [key, value] of new FormData(form)) {
        if (value) request.options[key] = form.elements[key].type === 'number' ? Number(value) : value;
      }
    }
    if (action === 'delete') request.confirm = true;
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
