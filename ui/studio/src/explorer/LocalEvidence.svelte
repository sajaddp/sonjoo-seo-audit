<script>
  import { onMount, tick } from 'svelte';
  import { api, formatDate } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { display } from './comparison.js';
  import Icon from '../Icon.svelte';
  import Backlinks from '../integrations/Backlinks.svelte';
  import Disavow from '../integrations/Disavow.svelte';
  import DataTable from '../start/DataTable.svelte';
  import InventoryLink from './InventoryLink.svelte';

  let { base, selection } = $props();
  const endpoint = $derived(base + '/evidence');
  let open = $state(false);
  let file, status;
  let source = $state(''), date = $state(''), format = $state('csv'), input = $state('');
  let fileStatus = $state(''), message = $state('');
  let busy = $state(false);
  let batch = $state(''), against = $state(''), outcome = $state(''), search = $state('');
  let data = $state.raw(null);
  let retry = $state(), saved = $state(), href = $state('');
  let offset = $state(0);
  let overflow = $state(false);
  const limit = 25;
  const counts = $derived(Object.entries(data?.counts ?? {}).map(([label, count]) => [label, t(label) + ' (' + count + ')']));
  const current = $derived(data?.imports.find(item => item.id === data.batch));
  // Lead with the address and measurements, even when the page wasn't crawled.
  const order = ([result, url, http, indexability, row, inputUrl, ...metrics]) =>
    [result, url, ...metrics, http, indexability, row, inputUrl];
  const headers = $derived(data && order(data.columns.map((name, i) => i === 1 ? 'Page URL' : name)));
  const rows = $derived(data?.rows.slice(offset, offset + limit).map(order) ?? []);

  onMount(() => { load(); });

  function importRows(csv) {
    open = true;
    format = 'csv';
    source = 'Majestic Fresh · URL';
    date = new Date().toISOString().slice(0, 10);
    file.value = fileStatus = '';
    input = csv;
  }

  async function readFile() {
    const selected = file.files[0];
    fileStatus = '';
    if (!selected) return;
    input = '';
    if (selected.size > 1024 * 1024) { fileStatus = t('Choose a file up to 1 MiB.'); return; }
    try {
      const text = new TextDecoder('utf-8', { fatal: true }).decode(await selected.arrayBuffer());
      if (file?.files[0] !== selected) return;
      input = text;
      format = /\.csv$/i.test(selected.name) ? 'csv' : 'list';
      fileStatus = t('Review the data before importing.');
    } catch {
      if (file?.files[0] === selected) fileStatus = t('Choose a UTF-8 text file. Unzip the download first.');
    }
  }

  function invalidate() {
    href = '';
    message = t('Apply selection to update the results.');
  }

  async function load(savedBatch) {
    busy = true;
    saved = retry = null;
    message = t('Loading evidence…');
    try {
      const params = new URLSearchParams();
      if (savedBatch) {
        params.set('batch', savedBatch);
        search = '';
      } else {
        for (const [key, value] of Object.entries({ batch, against, outcome, q: search })) {
          if (value) params.set(key, value);
        }
      }
      const result = await api(endpoint + '?' + params);
      data = result.batch ? result : null;
      if (!data) { message = t('No evidence imported yet.'); return; }
      batch = String(data.batch);
      against = String(data.against ?? '');
      outcome = params.get('outcome') ?? '';
      params.set('batch', batch);
      params.set('export', 'csv');
      href = endpoint + '?' + params;
      saved = savedBatch;
      offset = 0;
      message = '';
    } catch (error) {
      message = savedBatch ? t('Import #{id} was saved, but the results could not be loaded.', { id: savedBatch }) : error.message;
      if (savedBatch) { data = null; retry = savedBatch; }
    } finally {
      busy = false;
      if (savedBatch) {
        await tick();
        status?.focus({ preventScroll: true });
        status?.scrollIntoView({ block: 'center' });
      }
    }
  }

  async function save(event) {
    event.preventDefault();
    busy = true;
    fileStatus = '';
    message = t('Matching URLs…');
    try {
      const result = await api(endpoint, { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ source, date, format, input }) });
      file.value = source = date = input = '';
      format = 'csv';
      await load(result.batch);
    } catch (error) { message = error.message; }
    finally { busy = false; }
  }

  function watchTable(node) {
    const grid = node.querySelector('.table-scroll');
    const observer = new ResizeObserver(() => { overflow = grid.scrollWidth > grid.clientWidth; });
    observer.observe(grid);
    observer.observe(grid.querySelector('table'));
    return () => observer.disconnect();
  }
</script>

{#snippet imports(compare)}
  {#each data.imports as item}
    <option value={String(item.id)} disabled={compare && String(item.id) === batch}>#{item.id} · {item.date} · {item.source}</option>
  {/each}
{/snippet}

<div class="investigation-filter-form">
  <details><Backlinks endpoint={base + '/crawl'} {selection} {importRows}/></details>
  <details class="other-evidence" bind:open>
    <summary>{t('Import a CSV or URL list')}</summary>
    <form class="investigation-stack" onsubmit={save} inert={busy}>
      <p class="muted">{t('Join up to 1,000 rows (1 MiB) to this saved crawl. No requests to the site or changes to scores.')}</p>
      <div class="evidence-controls">
        <div class="field investigation-field">
          <label for="evidence-source">{t('Evidence source')}</label>
          <input id="evidence-source" required maxlength="120" placeholder={t('e.g. Sales export')} bind:value={source}/>
        </div>
        <div class="field investigation-field">
          <label for="evidence-date">{t('Observation date')}</label>
          <input id="evidence-date" type="date" required bind:value={date}/>
        </div>
        <div class="field investigation-field">
          <label for="evidence-format">{t('Format')}</label>
          <select id="evidence-format" bind:value={format}>
            <option value="csv">{t('CSV with URL column')}</option>
            <option value="list">{t('One URL per line')}</option>
          </select>
        </div>
        <div class="field investigation-field">
          <label for="evidence-file">{t('Load local file')}</label>
          <input id="evidence-file" type="file" accept=".csv,.txt" bind:this={file} onchange={readFile}/>
        </div>
      </div>
      <small role="status" class="muted">{fileStatus}</small>
      <div class="field investigation-field">
        <label for="evidence-input">{t('Paste or review data')}</label>
        <textarea id="evidence-input" required rows="4" spellcheck="false" placeholder={'url,visits\nhttps://example.com/,42'} dir="ltr" bind:value={input}></textarea>
      </div>
      <div class="evidence-controls"><button type="submit">{t('Import evidence')}</button></div>
    </form>
  </details>
  {#if data}
    <form class="investigation-stack" inert={busy} oninput={invalidate} onsubmit={event => { event.preventDefault(); load(); }}>
      <div class="evidence-controls">
        <div class="field investigation-field">
          <label for="evidence-batch">{t('Current import')}</label>
          <select id="evidence-batch" bind:value={batch} onchange={() => { if (against === batch) against = ''; outcome = ''; }}>
            {@render imports(false)}
          </select>
        </div>
        <div class="field investigation-field">
          <label for="evidence-against">{t('Compare with')}</label>
          <select id="evidence-against" bind:value={against} onchange={() => outcome = ''}>
            <option value="">{t('No comparison')}</option>
            {@render imports(true)}
          </select>
        </div>
        <div class="field investigation-field">
          <label for="evidence-outcome">{t('Result')}</label>
          <select id="evidence-outcome" bind:value={outcome}>
            <option value="">{t('All results')}</option>
            {#each counts as [id, label]}<option value={id}>{label}</option>{/each}
          </select>
        </div>
        <div class="field investigation-field">
          <label for="evidence-search">{t('Search evidence')}</label>
          <input id="evidence-search" type="search" placeholder={t('URL or value')} bind:value={search}/>
        </div>
      </div>
      <div class="evidence-controls">
        <button type="submit">{t('Apply selection')}</button>
        {#if href}<a class="investigation-download" {href}><Icon name="download" size={16}/> {t('Evidence CSV')}</a>{/if}
      </div>
    </form>
  {/if}
  <p class="investigation-result-status" role="status" tabindex="-1" bind:this={status}>
    {#if message}
      {message}
      {#if retry}<button type="button" onclick={() => load(retry)}>{t('Reload results')}</button>{/if}
    {:else}
      {#if saved}<strong>{t('Import #{id} saved.', { id: saved })}</strong>{/if}
      <span>{counts.map(([, label]) => label).join(' · ')}</span>
    {/if}
  </p>
  {#if data && href}
    <small class="muted">{[t('Saved {date}', { date: formatDate(current.imported) }), data.note].filter(Boolean).join(' · ')}</small>
    {#if rows.length}
      <div class="investigation-stack" {@attach watchTable}>
        {#if overflow}<small class="muted">{t('Scroll sideways to see all columns.')}</small>{/if}
        <DataTable {headers} label={t('Local URL observations')}>
          {#each rows as row}
            <tr>
              {#each row as value, index}
                <td>
                  {#if index === 1 && value}<InventoryLink url={value}/>
                  {:else}{display(index === 1 ? row.at(-1) : value)}{/if}
                </td>
              {/each}
            </tr>
          {/each}
        </DataTable>
        {#if data.rows.length > limit}
          <div class="evidence-controls">
            <button type="button" onclick={() => offset -= limit} disabled={!offset}>{t('Previous rows')}</button>
            <span>{t('{start}–{end} of {total}', { start: offset + 1, end: offset + rows.length, total: data.rows.length })}</span>
            <button type="button" onclick={() => offset += limit} disabled={offset + limit >= data.rows.length}>{t('Next rows')}</button>
          </div>
        {/if}
      </div>
    {:else}<p>{t('No matching evidence.')}</p>{/if}
  {/if}
  <details class="investigation-disclosure">
    <summary><span>{t('Manual disavow export')}</span><Icon name="chevronDown" size={15}/></summary>
    <div class="investigation-disclosure-body"><div class="stack"><Disavow/></div></div>
  </details>
</div>
