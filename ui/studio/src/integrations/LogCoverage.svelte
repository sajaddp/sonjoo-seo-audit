<script>
  import { tick } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { counting, evidenceSources, logRequest, nameHint } from '../../../workbench/logs.js';
  import { isolateLtr, t } from '../../../workbench/locale.js';
  import DataTable from './DataTable.svelte';
  import LogExport from './LogExport.svelte';
  import LogPage from './LogPage.svelte';
  import LogScope from './LogScope.svelte';

  let { project, label, zone, drill, goToImport } = $props();
  const formats = { 'URL list': 'urls.txt', CSV: 'inventory.csv', 'Sitemap XML': 'sitemap.xml',
    'Excel XLSX': 'inventory.xlsx', 'Website Audit': 'YYYY-MM-DD-…' };
  const limits = { maxRows: 'Rows (default 1,000,000)', inputMib: 'Input MiB (default 1024)', storageMib: 'Storage MiB (up to project limit)' };
  const filters = { '': 'All URLs', observed: 'Observed', unobserved: 'Not observed', 'log-only': 'Log only', orphan: 'Potential orphans',
    ambiguous: 'Ambiguous', unresolved: 'Unresolved', 'previous-only': 'Previous period only',
    added: 'New since previous period', removed: 'Absent since previous period' };
  const searchFields = { key: 'URL identifier', state: 'Coverage state', path: 'Private path', data: 'Private columns' };
  const dates = { from: 'From', until: 'Until (exclusive)', previousFrom: 'Previous from', previousUntil: 'Previous until (exclusive)' };
  const selected = new SvelteSet();
  let form = $state(), coverage = $state(), output = $state();
  let kind = $state('URL list');
  let file = $state('');
  let dirty = false;
  let items = $state.raw([]);
  let primary = $state('');
  let comparison = $state('');
  let message = $state('');
  let updating = $state(false);
  let progress = $state(null);
  let cancel = $state(false);
  let pending = $state();
  let result = $state.raw(null);
  let error = $state('');
  let revision = 0;

  export function hasDraft() { return dirty; }

  function clear() {
    pending?.abort();
    pending = result = null;
    error = '';
    selected.clear();
  }

  export function update(datasets = []) {
    clear();
    items = datasets;
    primary = items[0]?.name ?? '';
    comparison = '';
  }

  export function reset() {
    revision++;
    form.reset();
    coverage.reset();
    dirty = updating = cancel = false;
    progress = null;
    kind = 'URL list';
    file = message = '';
    update();
  }

  function submit(event) {
    event.preventDefault();
    const inputs = form.elements;
    const dataset = { name: inputs.datasetName.value };
    for (const key of Object.keys(limits)) if (inputs[key].value) dataset[key] = Number(inputs[key].value);
    if (kind === 'Website Audit') dataset.audit = file.trim();
    else Object.assign(dataset, { file: file.trim(), csv: kind === 'CSV', date: inputs.date.value });
    const lines = input => input.value.split(/\r?\n/).map(s => s.trim()).filter(Boolean);
    if (kind === 'Sitemap XML') dataset.members = lines(inputs.members);
    if (kind === 'Excel XLSX') Object.assign(dataset, { sheets: lines(inputs.sheets), urlColumn: inputs.column.value.trim() });
    change('dataset', dataset);
  }

  async function change(action, data) {
    if (updating || !project) return;
    if (action === 'removeDataset' && !window.confirm(t('Remove {name} from this project?', { name: isolateLtr(data.name) }))) return;
    const version = revision;
    updating = true;
    cancel = false;
    message = 'Updating datasets…';
    try {
      const current = project;
      let response = await logRequest({ project: current, action, background: true, dataset: data, confirm: action === 'removeDataset' });
      while (response.state === 'running') {
        if (version !== revision) return;
        progress = (response.progress?.events ?? 0).toLocaleString();
        await new Promise(resolve => setTimeout(resolve, 400));
        if (version !== revision) return;
        response = await logRequest({ project: current, action: cancel ? 'cancel' : 'status' });
      }
      if (!response.datasets) response = await logRequest({ project: current, action: 'status' });
      if (version !== revision) return;
      if (action === 'dataset' && !response.datasets?.some(item => item.name === data.name)) throw new Error('Dataset import did not complete.');
      update(response.datasets);
      if (action === 'dataset') { primary = data.name; dirty = false; }
      message = data.name + (action === 'dataset' ? ' saved' : ' removed');
    } catch (reason) {
      if (version === revision) message = reason.message;
    } finally {
      if (version === revision) { updating = false; progress = null; }
    }
  }

  async function load(after) {
    const inputs = coverage.elements;
    const query = { after, verify: inputs.verify.checked, reveal: inputs.reveal.checked, botsOnly: inputs.botsOnly.checked };
    if (inputs.search.value.trim()) Object.assign(query, { search: inputs.search.value.trim(), field: inputs.field.value });
    for (const key of ['identity', 'dataset', 'compare', 'filter', 'bot', 'source', ...Object.keys(dates)]) {
      const input = inputs.namedItem(key);
      if (input.value.trim()) query[key] = input.type === 'number' ? Number(input.value) : input.value.trim();
    }
    clear();
    const request = pending = new AbortController();
    try {
      const data = await logRequest({ project, action: 'coverage', coverage: query }, request.signal);
      if (!request.signal.aborted) result = { data, query };
    } catch (reason) {
      if (!request.signal.aborted) error = reason.message;
    } finally {
      if (pending === request) pending = null;
    }
  }

  function audit() {
    sessionStorage.setItem('logAuditUrls', [...selected].join('\n'));
    location.assign('/run?mode=list&fromLogs=1');
  }
</script>

<form class="stack log-import" hidden={label !== 'Data Import' || !project} bind:this={form} oninput={() => dirty = true} onsubmit={submit}>
  <h2 tabindex="-1">{t('URL datasets')}</h2>
  <p class="muted">{t('Place local files in log-input. Use .xml for sitemaps and .xlsx for workbooks. A saved audit provides a read-only inventory snapshot.')}</p>
  <div class="log-options">
    <label class="field"><span class="label">{t('Dataset name')}</span><input name="datasetName" required maxlength="64" pattern="[a-z0-9_\-]+" placeholder="sitemap" aria-describedby="dataset-hint"/></label>
    <label class="field"><span class="label">{t('Input type')}</span>
      <select bind:value={kind} onchange={() => file = ''}>{#each Object.keys(formats) as type}<option>{type}</option>{/each}</select>
    </label>
    <label class="field"><span class="label">{kind === 'Website Audit' ? 'Saved audit ID' : 'Inbox filename'}</span><input required placeholder={formats[kind]} bind:value={file}/></label>
    <label class="field" hidden={kind === 'Website Audit'}><span class="label">{t('Observation date')}</span><input type="date" name="date" required disabled={kind === 'Website Audit'}/></label>
  </div>
  <label class="field" hidden={kind !== 'Sitemap XML'}><span class="label">{t('Local index members, one filename per line')}</span><textarea rows="2" name="members" placeholder="products.xml"></textarea></label>
  <div class="log-options" hidden={kind !== 'Excel XLSX'}>
    <label class="field"><span class="label">{t('Worksheets, one name per line')}</span><textarea rows="2" name="sheets" placeholder={t('First sheet by default')}></textarea></label>
    <label class="field"><span class="label">{t('URL column header')}</span><input name="column" value="URL"/></label>
  </div>
  <details>
    <summary>{t('Dataset limits')}</summary>
    <div class="log-options">
      {#each Object.entries(limits) as [name, text]}
        <label class="field"><span class="label">{t(text)}</span><input type="number" {name} min="1"/></label>
      {/each}
    </div>
  </details>
  <small class="muted" id="dataset-hint">{t('Dataset name ·')} {nameHint}</small>
  <div class="row"><button type="submit" class="button primary" disabled={updating}>{t('Save dataset')}</button></div>
  <div aria-live="polite">
    {#if progress !== null}
      <p>{progress} {t('rows processed')} <button type="button" disabled={cancel} onclick={() => cancel = true}>{t('Cancel dataset import')}</button></p>
    {:else}{message}{/if}
  </div>
  <div class="stack">
    {#each items as item}
      <div class="row">
        <span>{[item.name, item.kind, item.observed, item.urls + ' URLs', item.duplicates + ' duplicates', item.ambiguous + ' ambiguous', item.invalid + ' invalid'].join(' · ')}</span>
        <button type="button" disabled={updating} onclick={() => change('removeDataset', { name: item.name })}>{t('Remove')} {item.name}</button>
      </div>
    {/each}
  </div>
</form>

<form class="stack log-check" hidden={label !== 'Coverage'} bind:this={coverage}
  onsubmit={event => { event.preventDefault(); load(); }} oninput={event => { if (!output.contains(event.target)) clear(); }}>
  <h2 tabindex="-1">{t('Coverage')}</h2>
  <p class="muted">{items.length ? 'Compare requests by host, path and exact query across selected periods.'
    : 'Add a URL dataset to compare requests with a sitemap, URL list or saved audit. Check status to reload saved datasets.'}</p>
  <div class="log-options">
    <label class="field"><span class="label">{t('Primary dataset')}</span>
      <select name="dataset" required bind:value={primary}>
        <option value="">{t('Select a dataset')}</option>{#each items as d}<option value={d.name}>{d.name}</option>{/each}
      </select>
    </label>
    <label class="field"><span class="label">{t('Compare with')}</span>
      <select name="compare" bind:value={comparison}>
        <option value="">{t('None')}</option>{#each items as d}<option value={d.name}>{d.name}</option>{/each}
      </select>
    </label>
    <label class="field"><span class="label">{t('Coverage filter')}</span>
      <select name="filter">{#each Object.entries(filters) as [value, text]}<option {value}>{t(text)}</option>{/each}</select>
    </label>
    <label class="field"><span class="label">{t('Search all URLs')}</span><input type="search" name="search" maxlength="256"/></label>
    <label class="field"><span class="label">{t('Search field')}</span>
      <select name="field">{#each Object.entries(searchFields) as [value, text]}<option {value}>{t(text)}</option>{/each}</select>
    </label>
  </div>
  <details>
    <summary>{t('Time range and crawler filters')}</summary>
    <div class="log-options">
      <label class="field"><span class="label">{t('Crawler')}</span><input name="bot" placeholder="GPTBot, @retrieval" maxlength="1024"/></label>
      <label class="field"><span class="label">{t('Current identity')}</span>
        <select name="identity">
          <option value="">{t('All claims · unfiltered')}</option>
          {#each ['verified', 'contradicted', 'unverified', 'unknown'] as value}<option {value}>{value}</option>{/each}
        </select>
      </label>
      <label class="field"><span class="label">{t('Source file number')}</span><input name="source" min="1" type="number"/></label>
      {#each Object.entries(dates) as [name, text]}
        <label class="field"><span class="label" data-zone-label={text + ' · UTC'}>{t(text)} · {zone}</span><input {name} type="datetime-local" step="1"/></label>
      {/each}
    </div>
    <label><input type="checkbox" name="botsOnly"/> {t('Only recognized crawler claims')}</label>
    <label><input type="checkbox" name="verify"/> {t('Allow online verification (HTTPS feeds and DNS checks of public crawler IPs)')}</label>
  </details>
  <label><input type="checkbox" name="reveal"/> {t('Show private paths and imported columns on this device')}</label>
  <div class="row">
    <button type="submit" class="button primary" disabled={!items.length || !!pending}>{t('Compare coverage')}</button>
    <button type="button" onclick={async () => { goToImport(); await tick(); form.elements.datasetName.focus(); }}>{t('Add a URL dataset')}</button>
  </div>
  <div class="stack" aria-live="polite" bind:this={output}>
    {#if pending}<p>{t('Comparing…')}</p>
    {:else if error}<p role="alert">{error}</p>
    {:else if result}
      {const { data, query } = $derived(result)}
      <LogScope provenance={data.provenance}/>
      <div class="log-summary">
        <dl>
          <div><dt>{t('Matching URLs')}</dt><dd>{data.matched.toLocaleString()}</dd></div>
          {#each Object.entries(data.counts) as [key, count]}<div><dt>{key}</dt><dd>{count.toLocaleString()}</dd></div>{/each}
        </dl>
        <span>{t('Import')} {data.importState}</span>
        <span>{[data.dataset, data.comparison].filter(Boolean).map(d => d.name + ' · ' + d.observed).join(' / ')} · {data.zone}</span>
      </div>
      <LogExport {project} {query} view="coverage" count={data.matched} label="Coverage"/>
      <details>
        <summary>{t('Counting and verification')}</summary>
        <p>{counting(data.provenance.counting)}</p>
        <p>{query.identity || 'All claims · unfiltered'} {t('· Checked')} {data.verification.checkedAt}{t('. Current evidence cannot prove historical identity.')}</p>
        {#each evidenceSources(data.verification) as source}<p class="muted">{source}</p>{/each}
      </details>
      <p class="muted">{data.matching} {data.advisory}</p>
      <p class="muted">{t('Show private paths to select inventory URLs on this page. Only unambiguous addresses with a known protocol and no hidden query can be audited.')}</p>
      <button type="button" disabled={!selected.size} onclick={audit}>{t('Review selected URLs')}{selected.size ? ' (' + selected.size + ')' : ''}</button>
      <DataTable label="Coverage results" tableClass="log-coverage" columns={['URL / variant', 'Coverage', 'Requests', 'Previous', data.dataset.name, data.comparison?.name ?? 'Comparison']}>
        {#each data.rows as row}
          {const url = $derived(row.detail?.auditUrl)}
          <tr>
            <td>
              {#if url}
                <label><input type="checkbox" checked={selected.has(url)} onchange={event => event.currentTarget.checked ? selected.add(url) : selected.delete(url)}/> {t('Audit')} {url}</label>
              {:else}<bdi>{row.detail?.path ?? row.url}</bdi>{/if}
              <div>{row.variant}</div>
            </td>
            <td>{row.state}{#if row.orphanCandidate}<div>{t('Potential orphan')}</div>{/if}</td>
            <td>
              {#if row.events && row.variant !== 'unknown'}
                <button type="button" onclick={event => drill(row, query, event.currentTarget)}>{row.events === 1 ? '1 request' : row.events + ' requests'}</button>
              {:else}{row.events}{/if}
            </td>
            <td>
              {#if row.previous && row.variant !== 'unknown'}
                <button type="button" onclick={event => drill(row, { ...query, from: query.previousFrom, until: query.previousUntil }, event.currentTarget)}>{row.previous} {t('previous')}</button>
              {:else}{row.previous ?? '—'}{/if}
            </td>
            {#each ['primary', 'comparison'] as key}
              <td>
                {#if row[key]}
                  {t('Row')} {row[key].row}
                  {#each Object.entries(row[key].audit ?? row.detail?.[key] ?? {}) as [k, v]}<div>{k} · {v ?? 'Unknown'}</div>{/each}
                {:else}—{/if}
              </td>
            {/each}
          </tr>
        {/each}
      </DataTable>
      <LogPage {data} filename="log-coverage.json" label={t('Next URLs')} next={load}/>
    {/if}
  </div>
</form>
