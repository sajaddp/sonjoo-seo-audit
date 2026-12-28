<script>
  import { onMount } from 'svelte';
  import { post } from '../../../workbench/enrichment.js';
  import { t } from '../../../workbench/locale.js';
  import DataTable from './DataTable.svelte';

  let { url, root } = $props();
  const host = $derived(new URL(url).hostname);
  const key = $derived('sonjoo.rank.' + host);
  let keyword = $state('');
  let location = $state('');
  let device = $state('mobile');
  let records = $state.raw(null);
  let status = $state('');
  let busy = $state(false);
  const filters = $derived({ keyword: keyword.trim(), location: location.trim(), device });
  const rows = $derived(records?.filter(r => Object.entries(filters).every(([k, v]) => !v || r[k] === v)));
  const read = () => JSON.parse(localStorage.getItem(key) || '[]');

  function display() {
    if (!root.open) return;
    try {
      const entries = read();
      if (!Array.isArray(entries)) throw Error();
      records = entries.slice(0, 200);
    } catch { status = 'Browser history unavailable.'; }
  }

  onMount(() => {
    root.addEventListener('toggle', display);
    return () => root.removeEventListener('toggle', display);
  });

  async function measure() {
    const params = filters;
    if (!params.keyword || !params.location) {
      status = 'Enter a keyword and a city or country.';
      return;
    }
    busy = true;
    status = 'Checking…';
    let value;
    try {
      value = await post({ action: 'rank', url: new URL(url).origin, ...params });
    } catch (error) { value = { error: error.message }; }
    try {
      const entries = [{ ...params, ...value, at: new Date().toISOString() }, ...read()].slice(0, 200);
      localStorage.setItem(key, JSON.stringify(entries));
      records = entries;
      status = value.error ?? 'Recorded.';
    } catch { status = 'History could not be saved.'; }
    finally { busy = false; }
  }

  function clear() {
    if (!confirm('Clear rank history for ' + host + '?')) return;
    try { localStorage.removeItem(key); display(); }
    catch { status = 'Browser history unavailable.'; }
  }
</script>

<summary>{t('Google rank history')}</summary>
<p>{t('Send keyword, location and device to SerpApi. One paid lookup checks the first organic results page for {host}. Latest 200 observations stay in this browser.', { host })}</p>
<div class="row">
  <label class="field">{t('Keyword')}<input maxlength="180" dir="auto" bind:value={keyword}/></label>
  <label class="field">{t('Location')}<input maxlength="120" placeholder={t('City or country')} bind:value={location}/></label>
  <label class="field">{t('Device')}<select bind:value={device}><option value="mobile">{t('Mobile')}</option><option value="desktop">{t('Desktop')}</option></select></label>
  <button type="button" disabled={busy} onclick={measure}>{t('Check Google rank')}</button>
  <button type="button" disabled={busy} onclick={clear}>{t('Clear site history')}</button>
</div>
<p role="status">{status}</p>
<div class="stack">
  {#if rows}
    <DataTable label="Rank history" columns={['Google · SerpApi', t('Search'), 'Location', 'Rank', t('Change'), 'Landing URL']}>
      {#each rows as row, i}
        {const previous = $derived(rows.slice(i + 1).find(p => p.keyword === row.keyword && p.location === row.location))}
        {const change = $derived(row.position && previous?.position ? previous.position - row.position : null)}
        <tr>
          <td>{row.time || row.at}</td><td>{row.keyword}</td><td>{row.location}</td>
          <td>{row.position ?? (row.outside ? 'Outside first ' + row.outside : t('Unavailable'))}</td>
          <td>{change == null ? '—' : change > 0 ? '↑ ' + change : change < 0 ? '↓ ' + -change : '0'}</td>
          <td>{row.landing ?? row.error ?? '—'}</td>
        </tr>
      {/each}
    </DataTable>
  {/if}
</div>
