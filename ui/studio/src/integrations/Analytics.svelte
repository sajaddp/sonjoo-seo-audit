<script>
  import Icon from '../Icon.svelte';
  import { tick } from 'svelte';
  import { urlDetailHref } from '../../../workbench/core.js';
  import { post, matchLanding, selectionRows } from '../../../workbench/enrichment.js';
  import { t } from '../../../workbench/locale.js';
  import DataTable from './DataTable.svelte';

  let { endpoint, selection } = $props();
  const key = $derived('sonjoo.ga4.' + endpoint);
  let form = $state(), file = $state(), grid = $state();
  let property = $state('');
  let start = $state('');
  let end = $state('');
  let budget = $state(1);
  let busy = $state(false);
  let stopped = $state(false);
  let status = $state('');
  let authorization = $state('');
  let partial = $state.raw(null);
  let result = $state.raw(null);
  let offset = $state(0);

  async function check(disconnect = false) {
    authorization = '';
    try {
      if (disconnect) {
        partial = null;
        await post({ action: 'disconnect' });
      }
      status = (await post({ action: 'status' })).connected ? 'Connected with read-only access.' : t('Choose your Desktop app JSON to connect.');
    } catch (error) { status = error.message; }
  }

  async function connect() {
    authorization = '';
    try {
      const client = file.files[0];
      if (!client || client.size > 16384) throw Error(t('Choose a Desktop app JSON.'));
      const { client_id, client_secret } = JSON.parse(await client.text()).installed;
      const data = await post({ action: 'connect', installed: { client_id, client_secret } });
      authorization = data.authorizationUrl;
    } catch { status = t('Cannot connect. Check the Desktop app JSON.'); }
    finally { file.value = ''; }
  }

  async function display(snapshot, filters = selection().toString()) {
    const query = new URLSearchParams(filters);
    const { rows, total } = await selectionRows(endpoint, () => query, 20000);
    if (query.toString() !== selection().toString()) throw Error('Page filters changed. Reload the Analytics data.');
    const data = snapshot.data;
    const matches = matchLanding(rows.map(r => r.url), data);
    const missing = matches.filter(row => row.state === 'Missing').length;
    const duplicates = (data.rows?.length ?? 0) - (matches.length - missing);
    offset = 0;
    result = { snapshot, matches, summary:
      'Organic Search · ' + snapshot.property + ' · ' + snapshot.start + ' to ' + snapshot.end + ' · collected ' + snapshot.at + '. ' +
      rows.length + ' of ' + total + ' URLs in the current selection. ' +
      (data.rows?.length ? data.rows.length + (data.total == null ? '' : ' of ' + data.total) + ' landing rows. '
        : 'GA4 returned no organic landing pages for this period. ') +
      matches.filter(row => row.state === 'Matched').length + ' matched · ' + missing + ' missing. ' +
      (duplicates ? duplicates + ' duplicate rows. ' : '') +
      (data.incomplete || duplicates || rows.length < total ? 'Incomplete selection. ' : '') +
      'Exact host, path and query. Missing is unknown. ' + (data.thresholded ? 'Thresholding may apply. ' : '') +
      (data.loss ? 'Grouped rows may hide pages.' : ''),
    };
  }

  async function saved(action) {
    authorization = '';
    try {
      if (action === 'read') {
        const snapshot = JSON.parse(localStorage.getItem(key));
        if (!snapshot) throw Error('No snapshot saved.');
        await display(snapshot);
        status = '';
      } else if (action === 'save') {
        localStorage.setItem(key, JSON.stringify(result.snapshot));
        status = 'Saved locally.';
      } else {
        localStorage.removeItem(key);
        result = null;
        status = 'Removed.';
      }
    } catch (error) { status = action === 'read' ? error.message : 'Storage unavailable.'; }
  }

  async function navigate(step) {
    offset += step;
    await tick();
    grid.focus();
  }

  async function run(event) {
    event.preventDefault();
    if (busy) return;
    authorization = '';
    const query = { action: 'analytics', property, start, end };
    if (partial && Object.keys(query).some(key => query[key] !== partial[key])) {
      partial = null;
      status = 'Settings changed. Start a new GA4 request.';
      return;
    }
    busy = true;
    stopped = false;
    result = null;
    const filters = selection().toString();
    partial ??= { ...query, at: new Date().toISOString(), data: { rows: [] } };
    const { data } = partial;
    let message = '';
    try {
      for (let n = 0; n < budget && !stopped && data.rows.length < 20000; n++) {
        if (!form.isConnected || filters !== selection().toString()) {
          stopped = true;
          break;
        }
        status = 'GA4 · ' + data.rows.length + ' rows · request ' + (n + 1);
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
      status = [message, stopped && 'Cancelled.', resume && 'Incomplete. Resume to continue from this offset.'].filter(Boolean).join(' ');
    } catch (error) { status = error.message; }
    finally {
      if (!resume) partial = null;
      busy = false;
    }
  }
</script>

<summary><span>Google Analytics 4</span><Icon name="chevronDown" size={15}/></summary>
<div class="investigation-disclosure-body stack">
  <form class="stack" bind:this={form} onsubmit={run} oninput={event => { if (event.target.name !== 'budget') partial = null; }}>
    <p>{t('Enable Google Analytics Data API. Google receives your property ID and date range. Review high-traffic pages first. Scores stay unchanged.')}</p>
    <label class="field">{t('Desktop OAuth client')}<input type="file" accept=".json" bind:this={file} onchange={connect} disabled={busy}/></label>
    <div class="row">
      <button type="button" disabled={busy} onclick={() => check()}>{t('Check access')}</button>
      <button type="button" disabled={busy} onclick={() => check(true)}>{t('Disconnect')}</button>
    </div>
    <div class="row">
      <label class="field">{t('GA4 property ID')}<input inputmode="numeric" pattern="[0-9]+" required bind:value={property} disabled={busy}/></label>
      <label class="field">{t('From')}<input type="date" required bind:value={start} disabled={busy}/></label>
      <label class="field">{t('Through')}<input type="date" required bind:value={end} disabled={busy}/></label>
      <label class="field">{t('Request limit per run')}<input type="number" min="1" max="20" name="budget" required bind:value={budget} disabled={busy}/></label>
    </div>
    <p role="status">
      {#if authorization}<a href={authorization} target="_blank" rel="noreferrer">{t('Authorize Google Analytics')}</a> {t('then return and check access.')}
      {:else}{status}{/if}
    </p>
    <div class="row">
      <button class="primary" type="submit" disabled={busy}>{t(partial && !busy ? 'Resume GA4' : 'Read organic landing pages')}</button>
      {#if busy}
        <button type="button" disabled={stopped} onclick={() => { stopped = true; status = t('Stopping after the current request…'); }}>{t('Cancel')}</button>
      {/if}
      <button type="button" disabled={busy} onclick={() => saved('read')}>{t('Read saved snapshot')}</button>
      <button type="button" disabled={busy} onclick={() => saved('forget')}>{t('Forget snapshot')}</button>
    </div>
    {#if result}
      <div class="stack">
        <p>{result.summary}</p>
        <div>
          <DataTable bind:this={grid} label="Organic Search" columns={['Landing page', 'Match', 'Sessions', 'Key events']}>
            {#each result.matches.slice(offset, offset + 50) as row}
              <tr>
                <td>
                  {#if row.state === 'Matched'}
                    <a class="investigation-url-link investigation-address" href={urlDetailHref(row.url)} data-crawl-url={row.url}>{row.url}</a>
                  {:else}{row.url}{/if}
                </td>
                <td>{row.state}</td><td>{row.sessions ?? '—'}</td><td>{row.events ?? '—'}</td>
              </tr>
            {/each}
          </DataTable>
          {#if offset > 0}<button type="button" onclick={() => navigate(-50)}>{t('Previous results')}</button>{/if}
          {#if offset + 50 < result.matches.length}<button type="button" onclick={() => navigate(50)}>{t('More results')}</button>{/if}
        </div>
        <button type="button" onclick={() => saved('save')}>{t('Save snapshot in this browser')}</button>
      </div>
    {/if}
  </form>
</div>
