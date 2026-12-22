import { api, el, formatDate } from './core.js';

export function exportButton(text, onclick, style) {
  return el('button', { type: 'button', onclick, class: style }, text);
}

export function sheetDialog({ label, description, prepare, hasPaths = false }) {
  const link = (href, text) => el('a', { class: 'button primary', href, target: '_blank', rel: 'noopener noreferrer' }, text);
  const credentials = el('input', { type: 'file', accept: '.json', hidden: true, 'aria-label': 'Google Desktop app JSON' });
  const paths = el('input', { type: 'checkbox', autocomplete: 'off', onchange: () => preview() });
  const title = el('input', { value: 'Sonjoo · ' + label, maxlength: 120, required: true });
  const feedback = el('p', { role: 'status' });
  const content = el('div', { class: 'stack' });
  const close = exportButton('Close', () => dialog.close());
  const dialog = el('dialog', { class: 'panel sheets-dialog', 'aria-labelledby': 'sheets-heading' },
    el('div', { class: 'stack' },
      el('div', { class: 'row' }, el('h2', { id: 'sheets-heading' }, 'Export to Google Sheets'), close),
      el('p', { class: 'muted' }, description),
      el('p', {}, 'Review the data locally. Only Create spreadsheet sends these rows to Google Drive.'),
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
  const request = (action, values) => api('/api/sheets', {
    signal, method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ action, ...values }),
  });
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
      const data = await prepare(title.value, paths.checked, signal);
      feedback.textContent = data.tabs ? 'Review what will be sent to My Drive.' : 'Summary · ' + data.sheet + ' · Report settings';
      const create = exportButton('Create spreadsheet', () => upload(data.id), 'primary');
      const refresh = exportButton('Refresh preview', preview);
      refresh.hidden = true;
      title.oninput = () => {
        create.hidden = title.value.trim() !== data.title;
        refresh.hidden = !create.hidden;
      };
      const expire = () => {
        title.oninput = null;
        create.hidden = true;
        refresh.hidden = false;
        feedback.textContent = 'Preview expired. Refresh to check the latest data.';
      };
      if (signal.aborted) return;
      timer = setTimeout(expire, 300000);
      content.replaceChildren(el('label', { class: 'field' }, 'New spreadsheet name', title),
        ...(data.tabs ? auditPreview(data, create, refresh) : logPreview(data, hasPaths, paths, create, refresh)),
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

function auditPreview(data, create, refresh) {
  const details = [formatDate(data.auditedAt)];
  if (Number.isInteger(data.pages)) {
    details.push(data.pages.toLocaleString() + (data.pages === 1 ? ' page checked' : ' pages checked'));
  }
  return [
    el('div', {}, el('strong', {}, data.target), el('p', { class: 'muted' }, details.join(' · '))),
    el('dl', { class: 'sheets-tabs' }, data.tabs.map(tab => [
      el('dt', {}, tab.name), el('dd', {}, tab.rows.toLocaleString() + (tab.rows === 1 ? ' row' : ' rows')),
    ])),
    el('p', {}, 'The full report includes page URLs, findings and any custom extraction results. Check for private data before sending.'),
    el('div', { class: 'row' }, create, refresh),
  ];
}

function logPreview(data, hasPaths, paths, create, refresh) {
  const sample = el('details', {}, el('summary', {}, 'Preview all columns · first ' + data.sample.length + (data.sample.length === 1 ? ' row' : ' rows')),
    el('dl', {}, data.columns.map((key, index) => [
      el('dt', {}, key), el('dd', {}, data.sample.map(row => row[index] || '—').join(' · ')),
    ])));
  return [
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
  ].filter(Boolean);
}
