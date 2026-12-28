<script>
  import { onMount, untrack } from 'svelte';
  import { api, formatDate } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';

  let { label, description, prepare, hasPaths = false, close } = $props();
  let dialog = $state(), credentials = $state();
  let title = $state(untrack(() => 'Sonjoo · ' + label));
  let paths = $state(false);
  let step = $state('busy');
  let message = $state('');
  let preview = $state.raw(null);
  let link = $state('');
  const controller = new AbortController();
  const { signal } = controller;
  let timer, revision = 0;

  const request = (action, values) => api('/api/sheets', {
    signal, method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action, ...values }),
  });
  const rows = n => n === 1 ? t('1 row') : t('{count} rows', { count: n.toLocaleString() });

  function show(next, status) {
    clearTimeout(timer);
    revision++;
    step = next;
    message = status;
  }

  async function check(waiting = false) {
    if (!waiting) show('busy', t('Checking connection…'));
    const current = revision;
    try {
      const state = await request('status');
      if (signal.aborted || current !== revision) return;
      if (state.connected) return refresh();
      if (state.pending) {
        if (!waiting) show('setup', 'Waiting for Google. Finish signing in or choose your JSON file again.');
        timer = setTimeout(() => check(true), 1500);
      } else show('setup', waiting ? 'Sign-in cancelled or expired. Choose the file to try again.' : 'Connect your Google account');
    } catch (error) {
      if (current === revision) show('retry', error.message);
    }
  }

  async function connect() {
    const file = credentials.files[0];
    credentials.value = '';
    if (!file) return;
    show('busy', 'Checking your file…');
    try {
      let installed;
      if (file.size <= 16384) {
        try { installed = JSON.parse(await file.text())?.installed; } catch { /* Show a generic error without file contents. */ }
      }
      if (!installed?.client_id || !installed.client_secret) throw new Error('Choose a valid Desktop app JSON file.');
      const data = await request('connect', { installed: { client_id: installed.client_id, client_secret: installed.client_secret } });
      if (signal.aborted) return;
      link = data.authorizationUrl;
      show('sign-in', 'Select Sign in with Google, then return here. Your preview will appear automatically.');
      timer = setTimeout(() => check(true), 1500);
    } catch (error) { show('setup', error.message); }
  }

  async function disconnect() {
    if (!window.confirm(t('Revoke access? This may also disconnect other Google services in this project.'))) return;
    show('busy', 'Disconnecting…');
    try {
      await request('disconnect');
      show('setup', 'Disconnected.');
    } catch (error) { show('retry', error.message); }
  }

  async function refresh() {
    if (!title.trim()) title = 'Sonjoo · ' + label;
    show('busy', 'Preparing a private preview…');
    try {
      preview = await prepare(title, paths, signal);
      if (signal.aborted) return;
      show('preview', preview.tabs ? 'Review what will be sent to My Drive.' : 'Summary · ' + preview.sheet + ' · Report settings');
      timer = setTimeout(() => show('expired', 'Preview expired. Refresh to check the latest data.'), 300000);
    } catch (error) { show('failed', error.message); }
  }

  async function upload() {
    if (step !== 'preview' || title.trim() !== preview.title) return;
    show('upload', 'Creating your spreadsheet…');
    try {
      const data = await request('upload', { id: preview.id, confirm: true });
      link = data.url;
      show('created', 'Spreadsheet created in My Drive.');
    } catch (error) { show('retry', error.message); }
  }

  onMount(() => {
    dialog.showModal();
    check();
    return () => { clearTimeout(timer); controller.abort(); };
  });
</script>

{#snippet revoke()}
  <button type="button" onclick={disconnect}>{t('Disconnect and revoke access')}</button>
{/snippet}

<dialog bind:this={dialog} onclose={close} class="sheets-dialog" aria-labelledby="sheets-heading">
  <header class="row"><h2 id="sheets-heading">{t('Export to Google Sheets')}</h2><button type="button" onclick={() => dialog.close()}>{t('Close')}</button></header>
  <div class="stack sheets-body">
    <p>{description}</p>
    <p role="status" class="sheets-status">{message}</p>
    <input bind:this={credentials} onchange={connect} type="file" accept=".json" hidden aria-label={t('Google Desktop app JSON')}/>
    <div class="stack">
      {#if step === 'setup'}
        <p>{t('Choose your Google Desktop app JSON file. You can use the same file as Search Console. Sheets needs separate permission.')}</p>
        <div class="row"><button type="button" class="primary" onclick={() => credentials.click()}>{t('Choose JSON file')}</button></div>
        <details><summary>{t('Where do I get the JSON file?')}</summary>
          <p>{t('In Google Cloud, enable Google Drive API. Open Google Auth Platform → Clients, create a Desktop app client and download its JSON file.')}</p>
        </details>
        <small class="muted">{t('Credentials stay in memory. Google only grants access to files created or opened with this app. You can review your data before sending it.')}</small>
      {:else if step === 'sign-in' || step === 'created'}
        <div class="row">
          <a class="button primary" href={link} target="_blank" rel="noopener noreferrer">{step === 'created' ? 'Open spreadsheet' : t('Sign in with Google')}</a>
          {#if step === 'created'}{@render revoke()}{:else}<button type="button" onclick={() => credentials.click()}>{t('Change file')}</button>{/if}
        </div>
      {:else if step === 'upload'}
        <small>{t('Closing stops the upload. Check My Drive before retrying.')}</small>
      {:else if step === 'retry'}
        <div class="row"><button type="button" onclick={() => check()}>{t('Check connection')}</button></div>
      {:else if step !== 'busy'}
        <label class="field">{t('New spreadsheet name')}<input bind:value={title} maxlength="120" required dir="auto"/></label>
        {#if step === 'failed'}
          <div class="row"><button type="button" onclick={refresh}>{t('Retry preview')}</button>{@render revoke()}</div>
        {:else}
          {#if preview.tabs}
            <div><strong>{preview.target}</strong><p class="muted">{formatDate(preview.auditedAt)}{#if Number.isInteger(preview.pages)} · {preview.pages.toLocaleString()}{preview.pages === 1 ? ' page checked' : ' pages checked'}{/if}</p></div>
            <dl class="sheets-tabs">{#each preview.tabs as tab}<dt>{tab.name}</dt><dd>{rows(tab.rows)}</dd>{/each}</dl>
            <p>{t('The full report includes page URLs, findings and any custom extraction results. Check for private data before sending.')}</p>
          {:else}
            <strong>{rows(preview.rows)} · {preview.columns.length} {t('columns')}</strong>
            {#if hasPaths}
              <label><input type="checkbox" autocomplete="off" checked={paths} onchange={event => { paths = event.currentTarget.checked; refresh(); }}/> {t('Include hosts and paths in Google Sheets')}</label>
            {/if}
            <p class="muted">{preview.includePaths
              ? 'Google will receive page addresses without query strings. Check for sensitive paths before sharing.'
              : 'Page addresses stay private. URL IDs can be matched across exports.'}</p>
            {#if preview.includePaths && preview.sample.length}<p>{t('First address ·')} <strong>{preview.sample[0][0]}</strong></p>{/if}
            <details><summary>{preview.sample.length === 1 ? t('Preview all columns · first row') : t('Preview all columns · first {count} rows', { count: preview.sample.length })}</summary>
              <dl>{#each preview.columns as name, i}<dt>{name}</dt><dd>{preview.sample.map(row => row[i] || '—').join(' · ')}</dd>{/each}</dl>
            </details>
            <details><summary>{t('Preview summary and settings')}</summary>
              <dl>{#each [...preview.summary, ...preview.settings] as [name, value]}<dt>{name}</dt><dd>{String(value)}</dd>{/each}</dl>
            </details>
          {/if}
          <p class="muted">{t('Only Create spreadsheet sends these rows to Google Drive.')}</p>
          <div class="row sheets-actions">
            {#if step === 'preview' && title.trim() === preview.title}
              <button type="button" class="primary" onclick={upload}>{t('Create spreadsheet')}</button>
            {:else}
              <button type="button" onclick={refresh}>{t('Refresh preview')}</button>
            {/if}
            {@render revoke()}
          </div>
        {/if}
      {/if}
    </div>
  </div>
</dialog>
