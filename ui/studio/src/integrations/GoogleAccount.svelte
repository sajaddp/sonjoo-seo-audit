<script>
  import { onMount, tick } from 'svelte';
  import { api, formatDate, reportHref } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';

  let { settings = false } = $props();
  const post = (body, path = '/api/search-console') => api(path, {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
  const day = daysAgo => new Date(Date.now() - daysAgo * 86400000).toISOString().slice(0, 10);
  let panel = $state(), file = $state(), property = $state(), start = $state(), end = $state(), requestLimit = $state(), earlier = $state(), until = $state(), crawl = $state(), url = $state();
  let busy = $state(false);
  let connected = $state(false);
  let pending = $state(false);
  let setup = $state(false);
  let authorization = $state('');
  let status = $state(t('Checking connection…'));
  let feedback = $state('');
  let sites = $state.raw([]);
  let selected = $state('');
  let queries = $state(false);
  let devices = $state(false);
  let compare = $state(false);
  let offset = 0;
  let loading = $state(false);
  let more = $state(true);
  let inspecting = $state(false);
  let inspection = $state('');
  let results = $state('');
  let reports = $state.raw([]);
  let suggestions = $state.raw([]);

  function update(data) {
    connected = Boolean(data.connected);
    pending = Boolean(data.pending || data.authorizationUrl);
    setup = false;
    authorization = pending ? data.authorizationUrl || authorization : '';
    status = t('Status: ') + (connected ? t('Connected') : pending ? t('Waiting for Google') : t('Not connected'));
    if (pending) status += t('. After signing in, return here and refresh the status.');
    sites = data.properties ?? [];
    if (!sites.includes(selected)) selected = sites.length === 1 ? sites[0] : '';
  }

  async function run(body) {
    if (busy) return;
    busy = true;
    feedback = '';
    try {
      let data = await post(body);
      update(data);
      if (data.connected && !sites.length && body.action === 'status') {
        data = await post({ action: 'properties' });
        update(data);
      }
      if (data.connected && !sites.length) feedback = t('No verified properties available for this account.');
    } catch (error) {
      if (error.status === 401 || body.action === 'disconnect') update({});
      else if (body.action === 'status') status = t('Connection status unavailable');
      feedback = error.message;
    } finally { busy = false; }
  }

  async function connect() {
    const client = file.files[0];
    if (!client) return;
    file.value = '';
    try {
      if (client.size > 16384) throw new Error();
      const { installed } = JSON.parse(await client.text());
      if (!installed?.client_id || !installed.client_secret) throw new Error();
      await run({ action: 'connect', installed: { client_id: installed.client_id, client_secret: installed.client_secret } });
    } catch { feedback = t('Choose a Desktop app OAuth JSON file up to 16 KiB.'); }
  }

  export function refresh() { return run({ action: 'status' }); }

  export function input() {
    if (!sites.length) throw new Error(t('Connect to Google and select a verified property, or choose another option.'));
    if (![property, start, end, requestLimit].every(input => input.reportValidity()) || start.value > end.value) {
      throw new Error(t('Select a property and a valid date range.'));
    }
    const request = { method: 'google', property: selected, start: start.value, end: end.value, requestLimit: requestLimit.valueAsNumber };
    if (queries) {
      request.includeQueries = true;
      if (devices) request.includeDevices = true;
      if (compare) {
        if (!earlier.value || !until.value || earlier.value > until.value || until.value >= start.value) {
          throw new Error(t('Choose an earlier, non-overlapping comparison period.'));
        }
        request.compare = { start: earlier.value, end: until.value };
      }
    }
    return request;
  }

  async function load() {
    loading = true;
    results = '';
    try {
      const rows = await api('/api/audits?status=completed&limit=50&offset=' + offset);
      reports = [...reports, ...rows.filter(row => row.hasCrawlInventory)];
      offset += rows.length;
      more = rows.length === 50;
      inspection = reports.length ? '' : t('Choose a report with a saved crawl inventory.');
    } catch (error) { inspection = error.message; }
    finally { loading = false; }
  }

  async function suggest() {
    const id = crawl.value;
    suggestions = [];
    url.value = inspection = results = '';
    if (!id) return;
    try {
      const { rows } = await api('/api' + reportHref(id) + '/crawl?limit=100');
      if (crawl.value === id) suggestions = rows;
    } catch {
      if (crawl.value === id && !inspecting && !results) inspection = t('Suggestions unavailable. Paste an exact URL from this crawl.');
    }
  }

  async function inspect() {
    if (![property, crawl, url].every(input => input.reportValidity())) return;
    const href = reportHref(crawl.value);
    inspecting = true;
    results = '';
    inspection = t('Looking up index status…');
    try {
      await post({ action: 'inspect', property: selected, url: url.value }, '/api' + href + '/search-console');
      inspection = '';
      results = href + '#search-console';
    } catch (error) { inspection = error.message; }
    finally { inspecting = false; }
  }

  onMount(() => { refresh(); });
</script>

<svelte:window onfocus={() => { if (pending && panel.getClientRects().length) refresh(); }}/>

{#snippet propertyPicker()}
  <div class="field">
    <label class="label" for="google-property">{t('Search Console property')}</label>
    <select id="google-property" required bind:this={property} bind:value={selected} disabled={inspecting}>
      <option value="">{t('Select a property')}</option>
      {#each sites as site}<option value={site}>{site}</option>{/each}
    </select>
  </div>
{/snippet}

{#if settings}
  <div><h2 id="google-title">Google Search Console</h2>
    <p>{t('Connect for read-only access to search performance and URL inspection. You can also import Pages.csv when starting an audit.')}</p>
  </div>
{/if}
<div class="stack google-connection" inert={busy} bind:this={panel}>
  <p role="status" class="google-status" data-connected={String(connected)}>{status}</p>
  <div class="stack" hidden={!setup}>
    <p>{t('Choose the JSON file for your Google Cloud Desktop app. Sonjoo requests read-only access for up to one hour. ')}
      <a href="https://sajaddehshiri.ir/sonjoo-seo-audit/features/dashboard-reports/#google-search-console" target="_blank" rel="noopener noreferrer">{t('How to set up Google access')}</a>
    </p>
    <div class="field"><label class="label" for="google-client">{t('Desktop app JSON')}</label>
      <input id="google-client" type="file" accept=".json" bind:this={file} onchange={connect}/>
    </div>
  </div>
  <div class="row">
    {#if !connected && !pending && !setup}
      <button type="button" class="button primary" onclick={async () => { setup = true; await tick(); file.focus(); }}>{t('Connect to Google')}</button>
    {/if}
    {#if authorization}<a class="button primary" target="_blank" rel="noopener noreferrer" href={authorization}>{t('Sign in with Google')}</a>{/if}
    {#if connected || pending}
      <button type="button" class="button" onclick={() => run({ action: connected ? 'properties' : 'status' })}>{t(connected ? 'Refresh properties' : 'Refresh status')}</button>
      <button type="button" class="button" onclick={() => run({ action: 'disconnect' })}>{t(pending ? 'Cancel connection' : 'Disconnect and revoke access')}</button>
    {/if}
  </div>
  <p role="alert">{feedback}</p>
  <div class="stack" hidden={!sites.length}>
    {#if settings}
      <details ontoggle={event => { if (event.currentTarget.open && !offset && !loading) load(); }}>
        <summary>{t('Inspect a URL from a saved crawl')}</summary>
        <div class="stack">
          <p class="muted">{t('Check Google’s recorded index status. Google receives the full URL, including query parameters.')}</p>
          {@render propertyPicker()}
          <div class="field"><label class="label" for="google-crawl">{t('Saved crawl')}</label>
            <select id="google-crawl" required bind:this={crawl} disabled={inspecting} onchange={suggest}>
              <option value="">{t('Select a saved crawl')}</option>
              {#each reports as row}<option value={row.auditId}>{row.startUrl} · {formatDate(row.startedAt)} #{row.auditId.split('-').at(-1)}</option>{/each}
            </select>
          </div>
          <div class="row"><button type="button" class="button" hidden={!more} disabled={loading || inspecting} onclick={load}>{t('Load older reports')}</button></div>
          <div class="field"><label class="label" for="google-url">{t('Exact crawl URL to send to Google')}</label>
            <input id="google-url" type="url" list="google-urls" placeholder="https://example.com/page" required bind:this={url} disabled={inspecting}/>
          </div>
          <datalist id="google-urls">{#each suggestions as row}<option value={row.url}></option>{/each}</datalist>
          <div class="row">
            <button type="button" class="button" disabled={inspecting} onclick={inspect}>{t('Inspect URL')}</button>
            <p role="status">{#if results}<a href={results}>{t('View inspection results')}</a>{:else}{inspection}{/if}</p>
          </div>
        </div>
      </details>
    {:else}
      {@render propertyPicker()}
      <div class="row">
        <div class="field"><label class="label" for="google-start">{t('Start date')}</label><input id="google-start" type="date" required value={day(30)} bind:this={start}/></div>
        <div class="field"><label class="label" for="google-end">{t('End date')}</label><input id="google-end" type="date" required value={day(1)} bind:this={end}/></div>
        <div class="field"><label class="label" for="google-request-limit">{t('Request limit per run')}</label><input id="google-request-limit" type="number" min="1" max="120" value="20" required bind:this={requestLimit}/></div>
      </div>
      <label class="row"><input type="checkbox" aria-describedby="google-query-note" bind:checked={queries}/>{t('Analyze queries and find competing pages')}</label>
      <div class="stack" hidden={!queries}>
        <label class="row"><input type="checkbox" bind:checked={devices}/>{t('Include CTR by device')}</label>
        <label class="row"><input type="checkbox" bind:checked={compare}/>{t('Compare with an earlier period')}</label>
        <div class="row" hidden={!compare}>
          <div class="field"><label class="label" for="google-earlier-start">{t('Earlier start')}</label><input id="google-earlier-start" type="date" bind:this={earlier}/></div>
          <div class="field"><label class="label" for="google-earlier-end">{t('Earlier end')}</label><input id="google-earlier-end" type="date" bind:this={until}/></div>
        </div>
        <small class="muted">{t('Each extra breakdown uses additional Google quota.')}</small>
      </div>
      <small id="google-query-note" class="muted">{t('Request up to 20,000 query and page pairs from Google. Search terms stay with this audit, including when saved locally.')}</small>
      <p class="muted">{t('Google receives the property and dates in Pacific time. Sonjoo matches up to 20,000 top pages locally.')}</p>
    {/if}
  </div>
</div>
