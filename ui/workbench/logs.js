import { api, el, pageHeader } from './core.js';

function counting(value) {
  return value.raw + ' raw project requests · ' + value.adjusted + ' counted. ' +
    (value.rotations.length ? 'Review possible overlaps in Data Import.' : '');
}

function evidenceSources(verification) {
  return [
    ...verification.feeds.map(feed => [feed.source, feed.state, feed.fetchedAt ?? 'Evidence unavailable']),
    ...(verification.dnsLimited ? [['DNS limit reached. Additional addresses have unknown identity.']] : []),
    ...verification.dns.map(item => [item.source, item.method, item.state, item.checkedAt]),
    ...verification.static.map(item => [item.bot, item.method, item.source]),
    ...verification.ownership.map(item => ['AS' + item.asn, item.method, item.events + ' requests checked']),
  ].map(parts => el('p', { class: 'muted' }, parts.join(' · ')));
}

function importScope(data) {
  const sources = data.provenance.projectSources.filter(s => s.policy && s.policy !== 'default');
  if (!sources.length && !data.provenance.mixedPolicies) return null;
  return el('details', { open: data.provenance.mixedPolicies },
    el('summary', {}, data.provenance.mixedPolicies ? 'Different import filters apply. Compare periods with care.' : 'Import filters applied'),
    sources.map(s => el('p', {}, ['Source ' + s.id, s.bot, s.excluded + ' excluded', s.ignoreQueryKeys && 'Grouped without ' + s.ignoreQueryKeys.join(', '), s.policy].filter(Boolean).join(' · '))),
    el('p', {}, 'URL coverage uses exact requests. To change grouping or restore excluded events, reimport the original files into a new project.'));
}

function logRequest(body, signal) {
  return api('/api/logs', { signal, method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}

const nameHint = 'Use 1–64 lowercase letters, digits, hyphens or underscores.';

export function renderLogs(main) {
  const field = (title, control) => el('label', { class: 'field' },
    el('span', { class: 'label', ...(title !== 'Observed at (UTC)' && title.includes('UTC') && control.type === 'datetime-local' ? { 'data-zone-label': title } : {}) }, title), control);
  const project = el('input', { required: true, maxlength: 64, pattern: '[a-z0-9_\\-]+', placeholder: 'example-site' });
  const names = new Set();
  const picker = el('select', {}, el('option', { value: '' }, 'New project'));
  const savedProjects = field('Saved projects', picker);
  savedProjects.hidden = true;
  const newProject = field('Project', project);
  const hint = el('small', { class: 'muted', id: 'project-hint' }, nameHint);
  project.setAttribute('aria-describedby', hint.id);
  const files = el('textarea', { required: true, rows: 3, placeholder: 'access.log.1.gz\naccess.log', spellcheck: false });
  const options = [
    ['host', 'Fallback host', ''], ['fields', 'Field mapping', 'auto'], ['stream', 'Stream', 'default'],
    ['trustedProxies', 'Trusted proxy CIDRs (comma-separated)', ''],
    ['bot', 'Keep crawlers (names or @groups)', ''], ['includeUrl', 'Include paths and queries (regex)', ''],
    ['excludeUrl', 'Exclude matches first (regex)', ''], ['ignoreQueryKeys', 'Ignore query keys in groups (comma-separated)', ''],
    ['maxEvents', 'Project event limit', 1000000], ['storageMib', 'Database limit (MiB)', 1024],
    ['inputMib', 'Decoded input limit (MiB)', 1024], ['cacheMib', 'SQLite cache (MiB)', 4],
    ['seconds', 'Time limit (seconds)', 3600],
  ].map(([name, label, value]) => field(label, el('input', { name, value,
    ...(typeof value === 'number' ? { type: 'number', min: 1, required: true } : {}) })));
  const format = el('select', { name: 'format' }, ...['auto', 'common', 'w3c', 'elb', 'haproxy', 'json', 'csv', 'tsv'].map(value => el('option', { value }, value)));
  const header = el('input', { type: 'checkbox', name: 'header' });
  const start = el('button', { type: 'submit', class: 'button primary' }, 'Import logs');
  const sample = el('button', { type: 'button', onclick: () => {
    if ((dirty || evidence.hasDraft() || project.value) && !window.confirm('Replace these entries with a new sample project?')) return;
    resetProject('');
    let name = 'sample-logs';
    for (let i = 2; names.has(name); i++) name = 'sample-logs-' + i;
    project.value = name;
    run('sample', true);
  } }, 'Try 100 sample URLs');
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
  el('p', { class: 'muted' }, 'Place your access logs in ', el('code', {}, '~/.sonjoo/log-input'), ' (or log-input in your custom Sonjoo home). Enter one file, ZIP or folder name per line, oldest first.'),
  field('Access log filenames', files),
  el('details', {}, el('summary', {}, 'Log format and resource limits'),
    el('p', { class: 'muted' }, 'If your log omits the site name, enter its domain in Fallback host, for example shop.example.'),
    el('div', { class: 'log-options' }, field('Access log format', format), options, field('HAProxy UTC offset', el('input', { name: 'timezone', value: '+00:00' }))),
    el('label', {}, header, ' Skip header with manual CSV or TSV mapping')),
  el('div', { class: 'row' }, el('button', { type: 'button', onclick: () => form.reportValidity() && run('preview') }, 'Preview files'), start));
  const optionsByPage = {
    Overview: ['day', 'key', 'frequency'], Crawlers: ['bot', 'key', 'frequency'], URLs: ['variant', 'most', 'frequency'],
    'Response Codes': ['status', 'most', 'responses'], 'Crawl Budget': ['url', 'most', 'budget'],
    Performance: ['url', 'duration', 'cost'], 'AI traffic': ['ai', 'most', 'frequency'],
  };
  const preferences = {};
  const activity = crawlerActivity(project, field, preferences, charts =>
    run('preferences', false, { preferences: { ...preferences, charts } }), () => show('Overview'));
  const evidence = evidenceViews(project, field, (row, query, trigger) => {
    show('URLs', false);
    activity.drill(row, query, () => {
      show('Coverage');
      trigger.focus();
    });
  });
  const views = [...Object.keys(optionsByPage), 'Coverage', 'Data Import'];
  const panels = el('div', { class: 'log-tabs', role: 'group', 'aria-label': 'Log views' },
    views.map(label => el('button', { type: 'button', onclick: () => show(label) }, label)));
  const switcher = el('select', { 'aria-label': 'Log view', class: 'log-switcher',
    onchange: () => show(switcher.value) }, views.map(label => el('option', {}, label)));
  const zone = el('input', { value: 'UTC', placeholder: 'Europe/Lisbon', maxlength: 80 });
  const timeLabel = el('span', { class: 'muted' });
  const savePreferences = () => run('preferences', false, { preferences: { ...preferences, zone: zone.value.trim() } });
  const management = el('details', { class: 'log-manage' }, el('summary', {}, 'Manage project'),
    el('div', { class: 'row' }, field('Project time zone (IANA)', zone),
      el('button', { type: 'button', onclick: savePreferences }, 'Save time zone'), remove));
  const archive = el('input', { placeholder: 'shop.sonjoo', maxlength: 255, required: true });
  const destination = el('input', { placeholder: 'shop-copy', maxlength: 64, required: true, pattern: '[a-z0-9_\\-]+' });
  const budget = el('input', { type: 'number', min: 1, max: 16384, value: 1024, required: true });
  const transferResult = el('div', { role: 'status' });
  const backup = el('button', { type: 'button', onclick: () => transfer('backup') }, 'Create backup');
  const controls = el('fieldset', { class: 'stack' },
    el('legend', {}, 'Local project transfer'),
    el('p', {}, 'Backups contain sensitive data including IP addresses, paths and filenames. They are not encrypted. Only transfer them securely between trusted devices.'),
    el('p', { class: 'muted' }, 'Save to or restore from log-input in your Sonjoo home (normally ~/.sonjoo). Copy the .sonjoo file into that folder on the receiving device.'),
    el('div', { class: 'log-options' }, field('Backup filename', archive), field('Size limit per file (MiB)', budget)),
    el('div', { class: 'row' }, backup, field('Restore as new project', destination),
      el('button', { type: 'button', onclick: () => transfer('restorePreview') }, 'Preview restore')));
  const cancelTransfer = el('button', { type: 'button', hidden: true, onclick: () => { cancelTransfer.disabled = true; } }, 'Cancel transfer');
  const transfers = el('details', {}, el('summary', {}, 'Backup and restore'), controls, transferResult, cancelTransfer);
  controls.oninput = () => transferResult.replaceChildren();
  async function transfer(action, checksum) {
    const writing = action === 'backup';
    if (!archive.reportValidity() || !budget.reportValidity() || (!writing && !destination.reportValidity())) return;
    if (writing && !window.confirm('Save an unencrypted backup of ' + picker.value + ' to log-input?')) return;
    const target = writing ? picker.value : destination.value;
    const limit = Number(budget.value);
    let request = { action, project: target, files: [archive.value], checksum, confirm: true, options: { storageMib: limit, inputMib: limit } };
    controls.disabled = workspace.inert = management.inert = true;
    sample.disabled = picker.disabled = status.disabled = true;
    transferResult.textContent = 'Checking project…';
    try {
      let result = await logRequest(request);
      while (result.state === 'running') {
        cancelTransfer.hidden = false;
        transferResult.textContent = writing ? 'Creating backup…' : 'Restoring a new project…';
        await new Promise(resolve => setTimeout(resolve, 400));
        result = await logRequest({ project: target, action: cancelTransfer.disabled ? 'cancel' : 'status' });
      }
      if (writing) {
        transferResult.textContent = 'Saved ' + archive.value + ' in log-input · ' + result.size.toLocaleString() + ' bytes';
      } else if (action === 'restorePreview') {
        transferResult.replaceChildren(el('p', {}, 'Source ' + result.project + ' · Format v' + result.version + ' · ' +
          result.size.toLocaleString() + ' bytes · ' + (result.conflict ? 'Name already in use. Choose another name.' : 'New project ' + target)));
        if (!result.conflict) transferResult.append(el('button', { type: 'button', onclick: () => transfer('restore', result.checksum) }, 'Restore as new project'));
      } else {
        addProject(target);
        savedProjects.hidden = false;
        transferResult.textContent = 'Restored ' + target + '. Open it from Saved projects.';
      }
    } catch (error) {
      transferResult.textContent = error.message;
    } finally {
      controls.disabled = workspace.inert = management.inert = sample.disabled = picker.disabled = status.disabled = false;
      cancelTransfer.hidden = true;
      cancelTransfer.disabled = false;
    }
  }
  const workspace = el('div', { class: 'log-workspace' }, panels, switcher,
    form, evidence.form, evidence.coverage, activity.form);
  const listError = el('p', { class: 'muted', role: 'status' });
  main.replaceChildren(pageHeader({ title: 'Log analysis',
    description: 'See which pages crawlers request, how often they visit and what your server returns.' }),
    el('section', { class: 'panel log-panel log-header' },
      el('div', { class: 'row log-project' }, savedProjects, newProject, sample, status, stop, management),
      hint, listError, timeLabel, output, transfers), workspace);
  function show(label, load = true) {
    switcher.value = label;
    for (const button of panels.children) {
      const selected = button.textContent === label;
      button.setAttribute('aria-pressed', String(selected));
    }
    form.hidden = evidence.form.hidden = label !== 'Data Import';
    evidence.coverage.hidden = label !== 'Coverage';
    activity.form.hidden = !optionsByPage[label];
    activity.clear();
    resultLink.hidden = label !== 'Data Import';
    const counts = output.querySelector('[data-import-counts]');
    if (counts) counts.hidden = resultLink.hidden;
    if (resultLink.hidden) output.querySelector('details')?.removeAttribute('open');
    if (!activity.form.hidden) activity.open(label, ...optionsByPage[label], load);
  }
  let dirty = false;
  form.addEventListener('input', () => { dirty = true; });
  workspace.addEventListener('invalid', event => {
    for (let parent = event.target.closest('details'); parent; parent = parent.parentNode.closest('details')) {
      parent.open = true;
    }
  }, true);
  function selectProject(name) {
    project.value = picker.value = name;
    sample.hidden = newProject.hidden = hint.hidden = !!name;
    management.hidden = timeLabel.hidden = !name;
    status.hidden = !name && !listError.textContent;
    management.open = transfers.open = false;
    backup.hidden = !name;
    archive.value = name ? name + '.sonjoo' : '';
    destination.value = name ? name.slice(0, 59) + '-copy' : '';
    transferResult.replaceChildren();
    panels.hidden = switcher.hidden = evidence.form.hidden = !name;
    savedProjects.hidden = picker.options.length <= 1;
  }
  function resetProject(name) {
    dirty = false;
    form.reset();
    activity.reset();
    evidence.reset();
    show('Data Import');
    selectProject(name);
  }
  picker.onchange = () => {
    if ((dirty || evidence.hasDraft()) && !window.confirm('Switch projects and discard the current import settings and file entries?')) {
      picker.value = newProject.hidden ? project.value : '';
      return;
    }
    resetProject(picker.value);
    output.replaceChildren();
    if (project.value) run('status', true);
    else project.focus();
  };
  function addProject(name) {
    if (names.has(name)) return;
    names.add(name);
    picker.add(new Option(name, name));
  }
  logRequest({ action: 'list' }).then(({ projects }) => {
    projects.forEach(addProject);
    savedProjects.hidden = picker.options.length <= 1;
  }).catch(() => {
    status.hidden = false;
    listError.textContent = 'Could not load projects. Enter a project name and check its status.';
  });
  const resultLink = el('button', { type: 'button', onclick: () => {
    show('Overview');
    activity.focus();
  } }, 'View results');

  resetProject('');
  let cancelling = false;
  async function run(action, open = false, change = {}) {
    if (!project.reportValidity()) return;
    const discard = action === 'status' && !picker.value && dirty;
    if (discard && !window.confirm('Opening a saved project will clear the import settings and file entries. Continue?')) return;
    if (action === 'import' && !picker.value && names.has(project.value)) {
      output.replaceChildren(el('p', { role: 'alert' }, 'This project already exists. Open it from Saved projects to add logs, or choose another name.'));
      project.focus();
      return;
    }
    const request = { project: project.value, action, ...change };
    if (action === 'import' || action === 'preview') {
      request.files = files.value.split('\n').map(s => s.trim()).filter(Boolean);
      request.options = {};
      for (const [key, value] of new FormData(form)) {
        if (key === 'header') request.options.header = true;
        else if (key === 'trustedProxies' || key === 'ignoreQueryKeys') request.options[key] = value.split(',').map(s => s.trim()).filter(Boolean);
        else if (value) request.options[key] = form.elements[key].type === 'number' ? Number(value) : value;
      }
    }
    if (action === 'delete') request.confirm = true;
    activity.clear();
    if (action !== 'preview') evidence.update();
    cancelling = false;
    const trigger = document.activeElement;
    workspace.inert = transfers.inert = true;
    for (const control of [start, sample, status, project, picker, files, remove]) control.disabled = true;
    output.replaceChildren('Checking project…');
    try {
      let body = request;
      for (;;) {
        const result = await logRequest(body);
        if (result.state !== 'running') {
          output.replaceChildren(el('h2', {}, `${request.project} · ${result.state}`));
          if (action === 'preview') {
            output.replaceChildren(el('h2', {}, 'File preview'), el('p', {}, 'First 128 lines or 128 KiB per file. Nothing saved. Adjust the mapping below and preview again if needed.'));
            for (const [i, file] of result.files.entries()) {
              const sample = file.sample;
              output.append(el('div', {}, el('strong', {}, [i + 1, file.name, file.state].join(' · ')),
                file.format && el('p', {}, [file.format, file.mapping, file.zone, file.kept + ' kept', file.excluded + ' excluded', file.rejected + ' rejected',
                  file.firstRejectedLine && 'First rejection on line ' + file.firstRejectedLine].filter(Boolean).join(' · ')),
                sample && el('p', {}, [sample.target, sample.timestamp, sample.offset, 'HTTP ' + (sample.status ?? 'unknown'),
                  sample.bytes != null && sample.bytes + ' bytes', sample.timeField && sample.timeField + ' → ' + sample.durationUs + ' µs'].filter(Boolean).join(' · '))));
            }
            output.scrollIntoView({ block: 'start' });
            break;
          }
          if (result.state === 'deleted') {
            names.delete(request.project);
            picker.selectedOptions[0].remove();
            resetProject('');
            break;
          }
          if (discard) {
            form.reset();
            dirty = false;
          }
          addProject(request.project);
          selectProject(request.project);
          Object.assign(preferences, result.preferences);
          zone.value = preferences.zone || 'UTC';
          timeLabel.textContent = 'Report time zone · ' + zone.value;
          for (const label of workspace.querySelectorAll('[data-zone-label]')) label.textContent = label.dataset.zoneLabel.replace('UTC', zone.value);
          evidence.update(result.datasets);
          if (result.reason) output.append(el('p', { role: 'alert' }, `File ${result.stoppedAtFile} · ${result.reason}`));
          const details = el('details', { open: action === 'import' }, el('summary', {},
            `${result.events.toLocaleString()} saved event${result.events === 1 ? '' : 's'} · ${result.sources} file${result.sources === 1 ? '' : 's'} · ${result.storageBytes.toLocaleString()} bytes on disk`),
            el('p', {}, `${result.malformed} malformed · ${result.possibleOverlaps} matching records · ${result.duplicateFiles ?? 0} duplicates skipped this time`),
            result.first && el('p', {}, `${result.first} – ${result.last}`),
            el('p', { class: 'muted' }, 'Missing fields · ', Object.entries(result.missing).map(([k, v]) => `${k} · ${v}`).join(', ')));
          resultLink.hidden = switcher.value !== 'Data Import';
          result.files?.forEach((file, i) => details.append(el('p', {}, ['File ' + (i + 1), file.state, file.source && 'Source ' + file.source,
            file.kept != null && file.kept + ' kept', file.excluded != null && file.excluded + ' excluded', file.rejected != null && file.rejected + ' rejected'].filter(Boolean).join(' · '))));
          const counts = el('div', { 'data-import-counts': '', hidden: resultLink.hidden }, el('p', {}, counting(result.counting)));
          output.append(details, counts);
          for (const match of result.counting.rotations) {
            counts.append(el('div', { class: 'row' },
              'Source ' + match.source + (match.previous ? ' · Matches source ' + match.previous : '') + ' · ' + match.otherMatches + ' other matches retained',
              match.boundary > 0 && el('button', { type: 'button', onclick: () => {
                if (window.confirm('Change counting for this rotation? Original events stay on disk.'))
                  run('overlap', false, { source: match.source, exclude: !match.excluded, confirm: true });
              } }, (match.excluded ? 'Restore ' : 'Exclude ') + match.boundary + ' boundary requests')));
          }
          if (result.counting.rotationSources > 256) counts.append(el('p', {}, 'Showing the latest 256 files with matches.'));
          output.append(resultLink);
          if (action === 'import' && result.state === 'complete') dirty = false;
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
      workspace.inert = transfers.inert = false;
      for (const control of [start, sample, status, project, picker, files, remove, stop]) control.disabled = false;
      if (output.contains(resultLink) && open) {
        show(action === 'sample' ? 'URLs' : 'Overview');
        if (action === 'sample') activity.focus();
      } else if (!activity.form.hidden && output.contains(resultLink)) show(switcher.value);
      if (document.activeElement === document.body) {
        if (action === 'delete' && !project.value) project.focus();
        else if (action === 'import' && !resultLink.hidden && output.contains(resultLink)) resultLink.focus();
        else if (trigger === picker || trigger === status) trigger.focus();
      }
      if (action === 'import') output.scrollIntoView({ block: 'nearest' });
    }
  }
}

function aiSummary(data) {
  const entries = Object.entries(data.providers);
  return el('section', {}, el('h3', {}, 'AI traffic by provider'),
    el('p', {}, 'Independent requests in this selection. Crawler claims and referrals do not prove visits by unique people, rankings or citations.'),
    (data.providers.Gemini || data.providers.Copilot) && el('p', {}, 'GoogleOther and Google-CloudVertexBot count as Google activity, bingbot as Microsoft activity. A request cannot prove use by Gemini or Copilot.'),
    data.filteredImport && el('p', {}, 'A crawler filter was applied at import. Referral coverage is incomplete.'),
    entries.length ? el('div', { class: 'table-scroll' }, el('table', {},
      el('thead', {}, el('tr', {}, ['Provider', 'Crawler requests', 'Observed referrals', 'Requests per referral'].map(name => el('th', { scope: 'col' }, name)))),
      el('tbody', {}, entries.map(([name, p]) => el('tr', {}, el('th', { scope: 'row' }, name),
        el('td', {}, p.crawlers), el('td', {}, p.referrals), el('td', {}, p.requestsPerReferral?.toFixed(2) ?? '—')))))) :
      el('p', {}, 'No matching provider signals.'),
    el('p', {}, `Referer not collected · ${data.notCollected} / Empty · ${data.missing} / Ambiguous · ${data.ambiguous} / Missing agent · ${data.unknownAgent} / Excluded bot referrals · ${data.botReferrals}`),
    el('p', { class: 'muted' }, 'A dash means no observed referrals, incomplete collection or a filter that can separate the two signals.'));
}

function crawlerActivity(project, field, preferences, saveCharts, compare) {
  const select = options => el('select', {}, Object.entries(options).map(([value, name]) => el('option', { value }, name)));
  const groups = { bot: 'Crawler', ai: 'AI source, day and landing page', agent: 'Unrecognized agents', device: 'Googlebot device', ip: 'IP address', url: 'URL path', variant: 'URL variant', directory: 'Directory',
    country: 'Estimated country', day: 'Day', hour: 'Hour', status: 'Status code', source: 'Source file', event: 'Request' };
  const group = select(groups);
  const search = el('input', { type: 'search', maxlength: 256 });
  const searchField = select({ key: 'Group key', url: 'URL identifier', bot: 'Crawler', status: 'HTTP status', country: 'Estimated country', source: 'Source number', path: 'Private path', ip: 'Private IP' });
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
  const bot = el('input', { placeholder: 'Googlebot, @search', maxlength: 1024 });
  const client = el('input', { placeholder: 'All addresses', maxlength: 64 });
  const identity = el('select', {}, el('option', { value: '' }, 'All results'),
    ...['verified', 'contradicted', 'unverified', 'unknown'].map(value => el('option', { value }, value)));
  const status = el('input', { type: 'number', min: 100, max: 599, placeholder: 'All codes' });
  const verify = el('input', { type: 'checkbox' });
  const reveal = el('input', { type: 'checkbox' });
  const output = el('div', { class: 'stack' });
  const submit = el('button', { type: 'submit', class: 'button primary' }, 'View activity');
  const title = el('h2', { tabindex: -1 });
  const paths = new Set();
  const interval = select({ day: 'Daily', hour: 'Hourly' });
  const mode = select({ separate: 'Separate paths', combined: 'Combined totals' });
  const chosen = el('div', { class: 'row' });
  const trends = el('div', { class: 'row' });
  function selection() {
    chosen.hidden = !paths.size;
    chosen.replaceChildren();
    if (!paths.size) return;
    chosen.append(el('span', {}, paths.size + ' of 6 paths selected'),
      el('button', { type: 'button', onclick: () => {
        paths.clear();
        selection();
        load();
      } }, 'Clear selection'));
    if (title.textContent !== 'Overview') chosen.append(el('button', { type: 'button', onclick: compare }, 'Compare in Overview'));
    else chosen.append(field('Selection', mode));
  }
  interval.onchange = mode.onchange = () => load();
  const filters = el('details', { class: 'log-filters' }, el('summary', {}, 'Filters and privacy'),
    el('div', { class: 'stack' },
      el('div', { class: 'log-options' }, field('Group by', group), field('Sort by', sort), field('Search all requests', search), field('Search field', searchField),
        field('From (UTC)', from), field('Until (UTC, exclusive)', until), field('Crawler name', bot),
        field('IP identifier', client), field('Current range check', identity), field('HTTP status', status),
        field('Outcome', outcome), field('Source number', source)),
      comparison,
      el('p', { class: 'muted' }, 'Combine names with @search, @training or @retrieval using commas.'),
      el('label', {}, botsOnly, ' Recognized crawlers only'),
      el('label', {}, verify, ' Allow downloading official IP lists, configured feeds and DNS checks of public crawler IPs'),
      el('label', {}, reveal, ' Show private IP addresses, request paths, destinations and filenames on this device'),
      el('div', { class: 'row' }, submit, el('button', { type: 'button', onclick: () => {
        const by = group.value;
        const order = sort.value;
        form.reset();
        group.value = by;
        sort.value = order;
        load();
      } }, 'Clear filters'))));
  const form = el('form', { class: 'panel stack log-panel', onsubmit: event => {
    event.preventDefault();
    load();
  } }, title, filters, chosen, output);
  form.addEventListener('input', event => {
    if (filters.contains(event.target)) output.replaceChildren(el('p', { class: 'muted' }, 'Select View activity to apply your changes.'));
  });
  let view = 'frequency';
  const counts = values => Object.entries(values).map(([k, v]) => k + ' · ' + v.toLocaleString()).join(', ');
  const metric = m => m.samples ? [m.average.toLocaleString(), el('br'),
    el('small', {}, m.min.toLocaleString() + ' – ' + m.max.toLocaleString() + ' · ' + m.samples + ' samples')] : 'Unavailable';

  async function load(after, requestsFor, back, bucket) {
    if (!project.reportValidity() || project.disabled) return;
    const query = { group: group.value, sort: sort.value, verify: verify.checked, reveal: reveal.checked,
      botsOnly: botsOnly.checked, after, requestsFor, noindex: noindex.checked };
    if (search.value.trim()) Object.assign(query, { search: search.value.trim(), field: searchField.value });
    for (const [key, input] of Object.entries({ bot, client, identity, status, outcome, from, until,
      source, url, variant, observation, observedAt, observedStatus })) {
      if (!input.value.trim()) continue;
      if (input.type === 'number') query[key] = Number(input.value);
      else if (key === 'observedAt') query[key] = input.value + 'Z';
      else query[key] = input.value.trim();
    }
    if (title.textContent === 'Overview') {
      if (!requestsFor && !bucket && (preferences.charts?.length ?? 1)) query.series = interval.value;
      if (paths.size) Object.assign(query, { urls: [...paths], separate: mode.value === 'separate' });
    }
    if (bucket) {
      Object.assign(query, { from: bucket.from, until: bucket.until, individual: true });
      if (bucket.url) query.urls = [bucket.url];
    }
    const focusResult = filters.contains(document.activeElement) || output.contains(document.activeElement) || back;
    filters.open = false;
    const pending = el('p', { role: 'status' }, 'Reading activity…');
    if (focusResult) title.focus();
    output.replaceChildren(pending);
    submit.disabled = true;
    try {
      const data = await logRequest({ project: project.value, action: 'crawlers', query });
      if (!pending.isConnected) return;
      const info = data.overview;
      const table = el('table', { class: 'lib-table log-activity' });
      const action = (name, onclick) => el('button', { type: 'button', onclick }, name);
      function explore(trigger, key, change, point) {
        const previous = [...output.childNodes];
        const state = [group.value, bot.value, client.value, search.value];
        change?.();
        if (group.value !== state[0] && searchField.value === 'key') search.value = '';
        load(undefined, key, action('Back to groups', () => {
          [group.value, bot.value, client.value, search.value] = state;
          output.replaceChildren(...previous);
          trigger.focus();
        }), point);
      }
      const label = row => {
        if (data.group === 'event') {
          return [`File ${row.source} · line ${row.line} · ${row.bot}`, el('br'), row.url,
            el('div', {}, row.first, row.offset && ' · Source offset ' + row.offset),
            row.device && el('div', {}, 'Device · ' + row.device), el('div', {}, 'Variant · ' + (row.variant ?? 'Unknown')),
            row.detail && el('div', {}, row.detail),
            row.upstreamStatus && el('div', {}, 'Upstream HTTP ' + row.upstreamStatus),
            row.destination && el('div', {}, 'Location · ' + (row.destinationDetail ?? row.destination)),
            action('Use URL', () => {
              url.value = row.url;
              variant.value = row.variant ?? '';
              filters.open = comparison.open = true;
              output.replaceChildren();
              observation.focus();
            })];
        }
        let key = row.key;
        if (data.group === 'bot' || data.group === 'ip') {
          key = action(row.key, event => explore(event.currentTarget, undefined, () => {
            if (data.group === 'bot') { bot.value = row.key; group.value = 'ip'; }
            else { client.value = row.key; group.value = 'url'; }
          }));
        }
        const path = row.key.split(':')[0];
        const choose = ['url', 'variant'].includes(data.group) && title.textContent !== 'Overview' &&
          el('label', {}, el('input', { type: 'checkbox', checked: paths.has(path), 'data-path': path, onchange: e => {
            if (e.target.checked && paths.size === 6) {
              e.target.checked = false;
              window.alert('Select up to six paths.');
              return;
            }
            if (e.target.checked) paths.add(path);
            else paths.delete(path);
            for (const box of table.querySelectorAll('[data-path]')) box.checked = paths.has(box.dataset.path);
            selection();
          } }), ' Compare path');
        return [key, choose, row.inconsistent && el('strong', { class: 'badge' }, 'Mixed HTTP statuses'),
          data.group === 'variant' && el('div', {}, 'Latest HTTP ' + (row.latestStatus ?? 'unknown') +
            (row.localLatestStatusAt ? ' · ' + row.localLatestStatusAt : '') + ' · Last crawl ' + row.daysSinceLastCrawl + ' days before ' + row.referenceDate),
          el('div', {}, row.totalBytes == null ? 'Bytes unavailable' : row.totalBytes.toLocaleString() + ' bytes · ' + row.bytes.samples + ' samples'),
          row.detail && el('div', {}, row.detail),
          el('div', {}, action('Requests', event => explore(event.currentTarget, row.key)))];
      };
      const chart = data.series && activityChart(data.series, preferences.charts, explore);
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
          [groups[data.group], 'Events', 'First / last (' + data.zone + ')', ...headers].map(name => el('th', { scope: 'col' }, name)))),
          el('tbody', {}, data.rows.map(row => el('tr', {}, el('td', { class: 'lib-primary-cell' }, label(row)),
            el('td', {}, row.events.toLocaleString()), el('td', {}, row.localFirst, el('br'), row.localLast),
            cells(row).map(value => el('td', {}, value))))));
      }
      renderTable();
      const download = exportPage(data, 'crawler-activity.json');
      const active = [query.bot, query.client, query.identity, query.status && 'HTTP ' + query.status,
        query.outcome, query.source && 'File ' + query.source, query.url, query.variant,
        query.from && 'From ' + query.from, query.until && 'Until (exclusive) ' + query.until,
        query.botsOnly && 'Recognized crawlers only', query.verify && 'Online verification enabled',
        query.reveal && 'Private details visible', requestsFor].filter(Boolean);
      const summary = el('div', { class: 'log-summary', role: 'status' },
        el('strong', {}, data.matched.toLocaleString() + (data.matched === 1 ? ' matching event' : ' matching events')),
        el('span', {}, data.matchingGroups + ' matching rows · ' + data.zone),
        (data.group === 'country' || query.field === 'country') && el('span', {}, 'Local country estimates · ' + (data.countries.vintage ?? 'Database missing') + (data.countries.available ? '' : ' · Unavailable') + ' · Country cannot prove identity.'),
        importScope(data),
        data.group === 'agent' && el('p', {}, 'Show private details to review product names. Add a reviewed name to logs/crawlers.json in Sonjoo home, then run this report again.'),
        el('span', {}, `Crawler claims · ${info.botEvents.toLocaleString()} / Distinct URLs · ${info.distinctUrls ?? 'Unknown'} / Paths · ${info.distinctPaths}`),
        info.events > 0 && el('span', {}, info.localFirst + ' — ' + info.localLast),
        el('span', {}, `${info.observedDays} observed day${info.observedDays === 1 ? '' : 's'} · ${info.daysWithoutObservations ?? 'Unknown'} day${info.daysWithoutObservations === 1 ? '' : 's'} without matching records. Log coverage may be incomplete.`));
      const notes = el('details', {}, el('summary', {}, 'Coverage and verification details'),
        el('p', {}, counting(data.provenance.counting)),
        el('p', {}, `Import ${data.importState} · ${info.sources} source files`),
        info.events > 0 && el('p', {}, counts(info.crawlers)),
        el('p', {}, 'A user agent is a claim. Range checks describe current IP ownership and cannot prove who made an earlier request.'),
        info.firstMissingRanges.length > 0 && el('p', { class: 'muted' }, 'First gaps (' + data.zone + ') · ' +
          info.firstMissingRanges.map(gap => gap.first === gap.last ? gap.first : gap.first + ' – ' + gap.last).join(', ')),
        info.unknownVariants > 0 && el('p', {}, `Query information unavailable for ${info.unknownVariants} requests. Repeat and variant counts cover known URLs only.`),
        data.observation && el('p', {}, `${data.observation.source} · ${data.observation.at} · HTTP ${data.observation.status} · ${data.observation.scope} comparison` +
          ` · ${data.observation.sameStatus} same · ${data.observation.differentStatus} different` +
          (data.observation.reportedNoindex ? ' · noindex reported separately' : '')),
        el('p', { class: 'muted' }, data.advisory),
        el('p', { class: 'muted' }, 'Checked ' + data.verification.checkedAt),
        ...evidenceSources(data.verification));
      notes.open = !!data.observation || info.firstMissingRanges.length > 0 || info.unknownVariants > 0;
      const exports = exportReport(project.value, 'crawlers', query, data.matchingGroups, title.textContent);
      output.replaceChildren(...[
        back && el('div', { class: 'row' }, back),
        active.length && el('p', { class: 'log-active' }, active.join(' · ')),
        summary, exports,
        data.aiTraffic && aiSummary(data.aiTraffic), !back && !trends.hidden && trends, chart, notes,
        el('div', { class: 'table-scroll', tabindex: 0, role: 'region', 'aria-label': 'Crawler activity results' }, table),
        el('div', { class: 'row' }, download, data.next && action('Next groups', () => load(data.next, requestsFor, back, bucket))),
      ].filter(Boolean));
      if (exports && !focusResult && document.activeElement === title) exports.scrollIntoView({ block: 'nearest' });
    } catch (error) {
      if (pending.isConnected) {
        output.replaceChildren(el('p', { role: 'alert' }, error.message));
        if (back) output.append(back);
      }
    } finally {
      submit.disabled = false;
    }
  }
  function drill(row, query, restore) {
    form.reset();
    comparison.open = false;
    group.value = 'event';
    url.value = row.url;
    variant.value = row.variant;
    bot.value = query.bot ?? '';
    botsOnly.checked = query.botsOnly;
    identity.value = query.identity ?? '';
    // Reuse the evidence from the comparison, including unavailable results.
    verify.checked = false;
    source.value = query.source ?? '';
    from.value = query.from?.replace(/Z$/, '') ?? '';
    until.value = query.until?.replace(/Z$/, '') ?? '';
    view = 'frequency';
    load(undefined, undefined, el('button', { type: 'button', onclick: restore }, 'Back to coverage'));
  }
  function open(label, by, order, mode, run) {
    title.textContent = label;
    selection();
    trends.hidden = label !== 'Overview';
    if (!trends.hidden) trends.replaceChildren(field('Time buckets', interval), chartSettings(preferences.charts, saveCharts));
    if (group.value !== by && searchField.value === 'key') search.value = '';
    group.value = by;
    sort.value = order;
    view = mode;
    if (run && project.value && form.reportValidity()) load();
  }
  return {
    form, drill, open, focus: () => title.focus(),
    reset() {
      paths.clear();
      form.reset();
      filters.open = comparison.open = false;
    },
    clear: () => output.replaceChildren(),
  };
}

const chartNames = { requests: 'Requests', urls: 'Distinct URLs', classes: 'HTTP responses by class',
  bytes: 'Transferred bytes', duration: 'Mean duration (µs)' };

function chartSettings(saved, save) {
  const panel = el('details', {}, el('summary', {}, 'Customize charts'));
  const order = [...(saved ?? ['requests'])];
  const list = el('div', { class: 'stack' });
  function render() {
    list.replaceChildren();
    for (const key of new Set([...order, ...Object.keys(chartNames)])) {
      const index = order.indexOf(key);
      const toggle = el('input', { type: 'checkbox', checked: index >= 0, onchange: () => {
        if (toggle.checked) order.push(key);
        else order.splice(index, 1);
        render();
        list.querySelector('[data-chart="' + key + '"]').focus();
      }, 'data-chart': key });
      list.append(el('div', { class: 'row' }, el('label', {}, toggle, ' ' + chartNames[key]),
        index > 0 && el('button', { type: 'button', 'aria-label': 'Move ' + chartNames[key] + ' up', onclick: () => {
          order.splice(index, 1);
          order.splice(index - 1, 0, key);
          render();
          list.querySelector('[data-chart="' + key + '"]').focus();
        } }, 'Move up')));
    }
  }
  render();
  panel.append(list, el('div', { class: 'row' },
    el('button', { type: 'button', onclick: () => save(order) }, 'Save charts'),
    el('button', { type: 'button', onclick: () => save(null) }, 'Reset charts')));
  return panel;
}

function activityChart(series, charts, drill) {
  if (series.notice) return el('p', { role: 'status' }, series.notice);
  if (!series.buckets.length) return el('p', {}, 'No matching requests for these filters.');
  const box = el('div', { class: 'stack' },
    el('small', {}, 'All filtered requests by ' + series.interval + '. Gaps mean no matching records. Select a time to inspect requests.'));
  for (const key of charts ?? ['requests']) {
    const value = b => ({ requests: b.events, urls: b.distinctUrls, classes: b.events,
      bytes: b.totalBytes, duration: b.durationUs.average })[key];
    const max = Math.max(1, ...series.buckets.map(value));
    const figure = el('figure', { class: 'log-chart' }, el('figcaption', { class: 'label' }, chartNames[key]));
    for (const b of series.buckets) {
      const n = value(b);
      const samples = key === 'bytes' ? b.byteSamples : key === 'duration' ? b.durationUs.samples : null;
      const detail = (n?.toLocaleString() ?? 'Unknown') + (samples == null ? '' : ' · ' + samples + ' samples');
      figure.append(el('button', { type: 'button', disabled: !b.events, onclick: event => drill(event.currentTarget, undefined, undefined, b) },
        el('span', {}, [b.time, b.url].filter(Boolean).join(' · ')),
        key === 'classes' && b.events ? el('span', { class: 'log-classes' },
          Object.entries(b.classes).map(([code, count]) => el('span', {}, code, ' · ', count,
            el('meter', { min: 0, max, value: count, 'aria-hidden': 'true' })))) :
          el('meter', { min: 0, max, value: n ?? 0, 'aria-hidden': 'true' }),
        el('strong', {}, b.events ? detail : 'Gap')));
    }
    box.append(figure);
  }
  return box;
}

function exportButton(text, onclick, style) {
  return el('button', { type: 'button', onclick, class: style }, text);
}

function exportReport(project, view, query, count, label) {
  if (!count) return '';
  const selection = { project, view, query };
  const hasPaths = view === 'coverage' || query.individual || query.requestsFor || ['url', 'variant', 'event'].includes(query.group);
  const excelPaths = el('input', { type: 'checkbox', autocomplete: 'off' });
  const feedback = el('span', { role: 'status' });
  const rows = count.toLocaleString() + (count === 1 ? ' row' : ' rows');
  const controls = el('div', { class: 'row' },
    el('strong', {}, 'Export all ' + rows),
    exportButton('Google Sheets', () => sheetDialog(selection, label, rows, hasPaths), 'primary'),
    exportButton('Download CSV', () => download('csv')), exportButton('Download Excel', () => download('xlsx')));
  let controller;
  const cancel = exportButton('Cancel export', () => controller?.abort());
  cancel.hidden = true;
  async function download(format) {
    const includePaths = format === 'xlsx' && excelPaths.checked;
    excelPaths.checked = false;
    controller = new AbortController();
    const { signal } = controller;
    cancel.hidden = false;
    controls.inert = true;
    feedback.textContent = 'Preparing export…';
    try {
      const name = 'sonjoo-logs.' + format;
      const handle = window.showSaveFilePicker && await window.showSaveFilePicker({ suggestedName: name });
      const response = await fetch('/api/logs', { signal, method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ action: 'export', format, ...selection, includePaths }) });
      if (!response.ok) throw new Error((await response.json()).error.message);
      if (handle) await response.body.pipeTo(await handle.createWritable(), { signal });
      else {
        const href = URL.createObjectURL(await response.blob());
        el('a', { href, download: name }).click();
        setTimeout(() => URL.revokeObjectURL(href), 10000);
      }
      feedback.textContent = 'Report ready.';
    } catch (error) {
      feedback.textContent = signal.aborted || error.name === 'AbortError' ? 'Cancelled.' : error.message;
    } finally { controller = null; controls.inert = false; cancel.hidden = true; }
  }
  return el('div', { class: 'stack' }, el('div', { class: 'row' }, controls, cancel, feedback),
    hasPaths && el('label', {}, excelPaths, ' Include hosts and paths in this Excel download (no query strings)'));
}

function sheetDialog(selection, label, rows, hasPaths) {
  const link = (href, text) => el('a', { class: 'button primary', href, target: '_blank', rel: 'noopener noreferrer' }, text);
  const credentials = el('input', { type: 'file', accept: '.json', hidden: true, 'aria-label': 'Google Desktop app JSON' });
  const paths = el('input', { type: 'checkbox', autocomplete: 'off', onchange: () => preview() });
  const title = el('input', { value: 'Sonjoo · ' + label, maxlength: 120, required: true });
  const feedback = el('p', { role: 'status' });
  const content = el('div', { class: 'stack' });
  const close = exportButton('Close', () => dialog.close());
  const dialog = el('dialog', { class: 'panel log-sheets', 'aria-labelledby': 'sheets-heading' },
    el('div', { class: 'stack' },
      el('div', { class: 'row' }, el('h2', { id: 'sheets-heading' }, 'Export to Google Sheets'), close),
      el('p', { class: 'muted' }, label + ' · ' + rows + ' across all pages with the current filters.'),
      feedback, credentials, content));
  const controller = new AbortController();
  const { signal } = controller;
  let timer;
  dialog.onclose = () => {
    clearTimeout(timer);
    controller.abort();
    dialog.remove();
  };
  document.body.append(dialog);
  dialog.showModal();
  const request = (format, values) => logRequest({ action: 'export', format, ...values }, signal);
  const choose = exportButton('Choose JSON file', () => credentials.click(), 'primary');
  const disconnect = exportButton('Disconnect and revoke access', async () => {
    if (!window.confirm('Revoke access? This may also disconnect other Google services in this project.')) return;
    busy('Disconnecting…');
    try {
      await request('disconnect');
      setup('Disconnected.');
    } catch (error) { retry(error); }
  });

  function busy(message) {
    clearTimeout(timer);
    feedback.textContent = message;
    content.replaceChildren();
  }
  function retry(error) {
    if (signal.aborted) return;
    feedback.textContent = error.message;
    content.replaceChildren(el('div', { class: 'row' }, exportButton('Check connection', () => check(false))));
  }
  function setup(message) {
    feedback.textContent = message;
    content.replaceChildren(
      el('p', {}, 'Choose your Google Desktop app JSON file. You can use the same file as Search Console. Sheets needs separate permission.'),
      el('div', { class: 'row' }, choose),
      el('details', {}, el('summary', {}, 'Where do I get the JSON file?'),
        el('p', {}, 'In Google Cloud, enable Google Drive API. Open Google Auth Platform → Clients, create a Desktop app client and download its JSON file.')),
      el('small', { class: 'muted' }, 'Credentials stay in memory. Google only grants access to files created or opened with this app.'));
  }
  credentials.onchange = async () => {
    const file = credentials.files[0];
    credentials.value = '';
    if (!file) return;
    busy('Checking your file…');
    try {
      let installed;
      if (file.size <= 16384) {
        try { installed = JSON.parse(await file.text())?.installed; } catch { /* Report a safe error below. */ }
      }
      if (!installed?.client_id || !installed.client_secret) throw new Error('Choose a valid Desktop app JSON file.');
      const data = await request('connect', { installed: { client_id: installed.client_id, client_secret: installed.client_secret } });
      feedback.textContent = 'Select Sign in with Google, then return here. Your preview will appear automatically.';
      content.replaceChildren(el('div', { class: 'row' }, link(data.authorizationUrl, 'Sign in with Google'),
        exportButton('Change file', () => credentials.click())));
      scheduleCheck();
    } catch (error) { setup(error.message); }
  };
  function scheduleCheck() {
    clearTimeout(timer);
    if (!signal.aborted) timer = setTimeout(() => check(true), 1500);
  }
  async function check(waiting) {
    if (!waiting) busy('Checking connection…');
    const step = content.firstChild;
    try {
      const state = await request('status');
      if (signal.aborted || step !== content.firstChild) return;
      if (state.connected) return preview();
      if (state.pending) {
        if (!waiting) setup('Waiting for Google. Finish signing in or choose your JSON file again.');
        scheduleCheck();
      } else setup(waiting ? 'Sign-in cancelled or expired. Choose the file to try again.' : 'Connect your Google account');
    } catch (error) { if (step === content.firstChild) retry(error); }
  }
  async function preview() {
    if (!title.value.trim()) title.value = 'Sonjoo · ' + label;
    busy('Preparing a private preview…');
    try {
      const data = await request('preview', { ...selection, title: title.value, includePaths: paths.checked });
      feedback.textContent = 'Summary · ' + data.sheet + ' · Report settings';
      const create = exportButton('Create spreadsheet', () => upload(data.id), 'primary');
      const refresh = exportButton('Refresh preview', preview);
      refresh.hidden = true;
      title.oninput = () => {
        create.hidden = title.value.trim() !== data.title;
        refresh.hidden = !create.hidden;
      };
      const sample = el('details', {}, el('summary', {}, 'Preview all columns · first ' + data.sample.length + (data.sample.length === 1 ? ' row' : ' rows')),
        el('dl', {}, data.columns.map((key, index) => [
          el('dt', {}, key), el('dd', {}, data.sample.map(row => row[index] || '—').join(' · ')),
        ])));
      const expire = () => {
        title.oninput = null;
        create.hidden = true;
        refresh.hidden = false;
        feedback.textContent = 'Preview expired. Refresh to check the latest data.';
      };
      if (signal.aborted) return;
      timer = setTimeout(expire, 300000);
      content.replaceChildren(el('label', { class: 'field' }, 'New spreadsheet name', title),
        el('strong', {}, data.rows.toLocaleString() + (data.rows === 1 ? ' row' : ' rows') + ' · ' + data.columns.length + ' columns'),
        hasPaths && el('label', {}, paths, ' Include hosts and paths in Google Sheets'),
        el('p', { class: 'muted' }, data.includePaths
          ? 'Google will receive page addresses without query strings. Check for sensitive paths before sharing.'
          : 'Page addresses stay private. URL IDs can be matched across exports.'),
        data.includePaths && el('p', {}, 'First address · ', el('strong', {}, data.sample[0][0])),
        el('div', { class: 'row' }, create, refresh), sample,
        el('details', {}, el('summary', {}, 'Preview summary and settings'),
          el('dl', {}, [...data.summary, ...data.settings].map(([key, value]) => [
            el('dt', {}, key), el('dd', {}, String(value)),
          ]))),
        el('div', { class: 'row' }, disconnect));
    } catch (error) {
      if (signal.aborted) return;
      feedback.textContent = error.message;
      content.replaceChildren(el('label', { class: 'field' }, 'New spreadsheet name', title),
        el('div', { class: 'row' }, exportButton('Retry preview', preview), disconnect));
    }
  }
  async function upload(id) {
    busy('Creating your spreadsheet…');
    content.append(el('small', {}, 'Closing stops the upload. Check My Drive before retrying.'));
    try {
      const data = await request('upload', { id, confirm: true });
      feedback.textContent = 'Spreadsheet created in My Drive.';
      content.replaceChildren(el('div', { class: 'row' }, link(data.url, 'Open spreadsheet'), disconnect));
    } catch (error) { retry(error); }
  }
  check(false);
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
  name.setAttribute('aria-describedby', 'dataset-hint');
  const kind = el('select', {}, ['URL list', 'CSV', 'Sitemap XML', 'Excel XLSX', 'Website Audit'].map(label => el('option', {}, label)));
  const file = el('input', { required: true, placeholder: 'inventory.csv' });
  const date = el('input', { required: true, type: 'date' });
  const dateField = field('Observation date', date);
  const inputField = field('Inbox filename', file);
  const message = el('div', { 'aria-live': 'polite' });
  const saved = el('div', { class: 'stack' });
  const limits = ['maxRows', 'inputMib', 'storageMib'].map(name => el('input', { type: 'number', name, min: 1 }));
  const add = el('button', { type: 'submit', class: 'button primary' }, 'Save dataset');
  const members = el('textarea', { rows: 2, placeholder: 'products.xml' });
  const sheets = el('textarea', { rows: 2, placeholder: 'First sheet by default' });
  const column = el('input', { value: 'URL' });
  const xmlFields = field('Local index members, one filename per line', members);
  const excelFields = el('div', { class: 'log-options' }, field('Worksheets, one name per line', sheets), field('URL column header', column));
  const lines = input => input.value.split(/\r?\n/).map(s => s.trim()).filter(Boolean);
  function chooseKind() {
    xmlFields.hidden = kind.value !== 'Sitemap XML';
    excelFields.hidden = kind.value !== 'Excel XLSX';
    const audit = kind.value === 'Website Audit';
    date.disabled = dateField.hidden = audit;
    inputField.firstChild.textContent = audit ? 'Saved audit ID' : 'Inbox filename';
    file.placeholder = !xmlFields.hidden ? 'sitemap.xml' : !excelFields.hidden ? 'inventory.xlsx' : audit ? 'YYYY-MM-DD-…' : kind.value === 'CSV' ? 'inventory.csv' : 'urls.txt';
    file.value = '';
  }
  kind.onchange = chooseKind;
  const form = el('form', { class: 'panel stack log-panel', onsubmit: event => {
    event.preventDefault();
    const dataset = { name: name.value };
    for (const limit of limits) if (limit.value) dataset[limit.name] = Number(limit.value);
    if (kind.value === 'Website Audit') dataset.audit = file.value.trim();
    else Object.assign(dataset, { file: file.value.trim(), csv: kind.value === 'CSV', date: date.value });
    if (!xmlFields.hidden) dataset.members = lines(members);
    if (!excelFields.hidden) Object.assign(dataset, { sheets: lines(sheets), urlColumn: column.value.trim() });
    change('dataset', dataset);
  } }, el('h2', {}, 'URL datasets'),
  el('p', { class: 'muted' }, 'Place local files in log-input. Use .xml for sitemaps and .xlsx for workbooks. A saved audit provides a read-only inventory snapshot.'),
  el('div', { class: 'log-options' }, field('Dataset name', name), field('Input type', kind), inputField, dateField), xmlFields, excelFields,
  el('details', {}, el('summary', {}, 'Dataset limits'), el('div', { class: 'log-options' },
    field('Rows (default 1,000,000)', limits[0]), field('Input MiB (default 1024)', limits[1]), field('Storage MiB (up to project limit)', limits[2]))),
  el('small', { class: 'muted', id: 'dataset-hint' }, 'Dataset name · ' + nameHint),
  el('div', { class: 'row' }, add), message, saved);

  let dirty = false;
  form.addEventListener('input', () => { dirty = true; });
  const dataset = el('select', { required: true });
  const compare = el('select');
  const filter = el('select', {}, el('option', { value: '' }, 'All URLs'),
    Object.entries({ observed: 'Observed', unobserved: 'Not observed', 'log-only': 'Log only', orphan: 'Potential orphans',
      ambiguous: 'Ambiguous', unresolved: 'Unresolved', 'previous-only': 'Previous period only',
      added: 'New since previous period', removed: 'Absent since previous period' })
      .map(([value, label]) => el('option', { value }, label)));
  const verify = el('input', { type: 'checkbox' });
  const identity = el('select', {}, el('option', { value: '' }, 'All claims · unfiltered'),
    ...['verified', 'contradicted', 'unverified', 'unknown'].map(value => el('option', { value }, value)));
  const search = el('input', { type: 'search', maxlength: 256 });
  const searchField = el('select', {}, ...Object.entries({ key: 'URL identifier', state: 'Coverage state', path: 'Private path', data: 'Private columns' }).map(([value,label]) => el('option', { value }, label)));
  const controls = { identity, dataset, compare, filter, bot: el('input', { placeholder: 'GPTBot, @retrieval', maxlength: 1024 }), source: el('input', { type: 'number', min: 1 }) };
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
  }, oninput: event => {
    if (!output.contains(event.target)) output.replaceChildren();
  } }, el('h2', {}, 'Coverage'),
  el('p', { class: 'muted' }, 'Save a URL dataset in Data Import, or check project status to load saved datasets. Compare the host, path and exact query across selected periods.'),
  el('div', { class: 'log-options' }, field('Primary dataset', dataset), field('Compare with', compare), field('Coverage filter', filter), field('Search all URLs', search), field('Search field', searchField)),
  el('details', {}, el('summary', {}, 'Time range and crawler filters'),
    el('div', { class: 'log-options' }, field('Crawler', controls.bot), field('Current identity', identity), field('Source file number', controls.source), timeFields),
    el('label', {}, bots, ' Only recognized crawler claims'), el('label', {}, verify, ' Allow online verification (HTTPS feeds and DNS checks of public crawler IPs)')),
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
    dirty = false;
    coverage.reset();
    chooseKind();
    message.replaceChildren();
    update();
  }
  async function change(action, data) {
    if (!project.reportValidity() || project.disabled || add.disabled) return;
    const pending = el('p', {}, 'Updating datasets…');
    message.replaceChildren(pending);
    add.disabled = true;
    try {
      const current = project.value;
      let result = await logRequest({ project: current, action, background: true, dataset: data, confirm: action === 'removeDataset' });
      let cancel = false;
      const stop = el('button', { type: 'button', onclick: () => { cancel = true; stop.disabled = true; } }, 'Cancel dataset import');
      while (result.state === 'running') {
        pending.replaceChildren(((result.progress?.events ?? 0).toLocaleString()) + ' rows processed ', stop);
        await new Promise(resolve => setTimeout(resolve, 400));
        result = await logRequest({ project: current, action: cancel ? 'cancel' : 'status' });
      }
      if (!result.datasets) result = await logRequest({ project: current, action: 'status' });
      if (action === 'dataset' && !result.datasets?.some(item => item.name === data.name)) throw new Error('Dataset import did not complete.');
      if (!pending.isConnected) return;
      update(result.datasets);
      if (action === 'dataset') {
        dataset.value = data.name;
        dirty = false;
      }
      message.textContent = data.name + (action === 'dataset' ? ' saved' : ' removed');
    } catch (error) {
      if (pending.isConnected) message.textContent = error.message;
    } finally { add.disabled = false; }
  }

  async function load(after) {
    if (!project.reportValidity() || project.disabled) return;
    const query = { after, verify: verify.checked, reveal: reveal.checked, botsOnly: bots.checked };
    if (search.value.trim()) Object.assign(query, { search: search.value.trim(), field: searchField.value });
    for (const [k, input] of Object.entries(controls)) {
      if (input.value.trim()) query[k] = input.type === 'number' ? Number(input.value) : input.value.trim();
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
      const selected = new Set();
      const audit = el('button', { type: 'button', disabled: true, onclick: () => {
        sessionStorage.setItem('logAuditUrls', [...selected].join('\n'));
        location.assign('/run?mode=list&fromLogs=1');
      } }, 'Review selected URLs');
      const selectUrl = row => {
        const url = row.detail?.auditUrl;
        if (!url) return null;
        return el('label', {}, el('input', { type: 'checkbox', onchange: event => {
          if (event.target.checked) selected.add(url);
          else selected.delete(url);
          audit.disabled = !selected.size;
          audit.textContent = 'Review selected URLs (' + selected.size + ')';
        } }), ' Audit ' + url);
      };
      const table = el('table', { class: 'lib-table log-coverage' },
        el('thead', {}, el('tr', {}, ['URL / variant', 'Coverage', 'Requests', 'Previous', data.dataset.name, data.comparison?.name ?? 'Comparison']
          .map(label => el('th', { scope: 'col' }, label)))),
        el('tbody', {}, data.rows.map(row => el('tr', {},
          el('td', { class: 'lib-primary-cell' }, selectUrl(row) ?? row.detail?.path ?? row.url, el('div', {}, row.variant)),
          el('td', {}, row.state, row.orphanCandidate && el('div', {}, 'Potential orphan')),
          el('td', {}, row.events && row.variant !== 'unknown' ?
            el('button', { type: 'button', onclick: event => drill(row, query, event.currentTarget) }, row.events === 1 ? '1 request' : row.events + ' requests') : String(row.events)),
          el('td', {}, row.previous && row.variant !== 'unknown' ?
            el('button', { type: 'button', onclick: event => drill(row, { ...query, from: query.previousFrom, until: query.previousUntil }, event.currentTarget) }, row.previous + ' previous') : row.previous ?? '—'), el('td', {}, evidence(row, 'primary')), el('td', {}, evidence(row, 'comparison'))))));
      output.replaceChildren(importScope(data) ?? '', el('p', {}, 'Import ' + data.importState), el('p', {}, data.matched + ' matching URLs · ' + data.zone),
        exportReport(project.value, 'coverage', query, data.matched, 'Coverage'), el('p', {}, counting(data.provenance.counting)),
        el('p', {}, (query.identity || 'All claims · unfiltered') + ' · Checked ' + data.verification.checkedAt + '. Current evidence cannot prove historical identity.'),
        ...evidenceSources(data.verification),
        el('p', {}, [data.dataset, data.comparison].filter(Boolean).map(d => d.name + ' · ' + d.observed).join(' / ')),
        el('p', {}, Object.entries(data.counts).map(([k, n]) => k + ' · ' + n).join(' / ')),
        el('p', { class: 'muted' }, data.matching + ' ' + data.advisory),
        el('p', { class: 'muted' }, 'Show private paths to select inventory URLs on this page. Only unambiguous addresses with a known protocol and no hidden query can be audited.'), audit,
        el('div', { class: 'table-scroll', tabindex: 0, role: 'region', 'aria-label': 'Coverage results' }, table),
        el('div', { class: 'row' }, exportPage(data, 'log-coverage.json'), data.next &&
          el('button', { type: 'button', onclick: () => load(data.next) }, 'Next URLs')));
    } catch (error) {
      if (pending.isConnected) output.replaceChildren(el('p', { role: 'alert' }, error.message));
    } finally { submit.disabled = false; }
  }
  reset();
  return { form, coverage, update, reset, hasDraft: () => dirty };
}
