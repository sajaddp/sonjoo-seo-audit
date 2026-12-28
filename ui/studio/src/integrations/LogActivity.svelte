<script>
  import { tick, onDestroy } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { groups, logRequest } from '../../../workbench/logs.js';
  import { t } from '../../../workbench/locale.js';
  import LogExport from './LogExport.svelte';
  import LogSummary from './LogSummary.svelte';
  import LogTable from './LogTable.svelte';
  import LogCharts from './LogCharts.svelte';
  import LogPage from './LogPage.svelte';

  let { project, label, options, preferences, saveCharts, compare } = $props();
  const searchFields = { key: 'Group key', url: 'URL identifier', bot: 'Crawler', status: t('HTTP status'),
    country: 'Estimated country', source: 'Source number', path: 'Private path', ip: 'Private IP' };
  const sorts = { key: 'Group key', most: 'Most requests', least: 'Fewest requests',
    bytes: 'Largest average response', duration: 'Slowest average request' };
  const outcomes = { '': t('All outcomes'), client: '4xx', server: '5xx', permanent: 'Permanent redirect',
    temporary: 'Temporary redirect', missing: 'Missing status', other: 'Other responses' };
  const paths = new SvelteSet();
  const overview = $derived(label === 'Overview');
  const zone = $derived(preferences.zone || 'UTC');
  let form = $state(), title = $state(), toolbar = $state(), output = $state(), filters = $state(), comparison = $state();
  let interval = $state('day');
  let mode = $state('separate');
  let reading = $state();
  let message = $state('');
  let error = $state('');
  let result = $state.raw(null);
  let back = $state.raw(null);

  export function clear() {
    reading?.abort();
    reading = null;
    result = back = null;
    message = error = '';
  }
  onDestroy(clear);

  export function reset() {
    clear();
    paths.clear();
    form.reset();
    interval = 'day';
    mode = 'separate';
    filters.open = comparison.open = false;
  }

  export function open(loadData) {
    const { group, sort, search, field } = form.elements;
    if (group.value !== options[0] && field.value === 'key') search.value = '';
    [group.value, sort.value] = options;
    if (loadData && form.reportValidity()) load();
  }

  export function drill(row, query, restore) {
    form.reset();
    comparison.open = false;
    const inputs = form.elements;
    inputs.group.value = 'event';
    inputs.url.value = row.url;
    inputs.variant.value = row.variant;
    inputs.bot.value = query.bot ?? '';
    inputs.botsOnly.checked = query.botsOnly;
    inputs.identity.value = query.identity ?? '';
    inputs.source.value = query.source ?? '';
    inputs.from.value = query.from?.replace(/Z$/, '') ?? '';
    inputs.until.value = query.until?.replace(/Z$/, '') ?? '';
    load(undefined, undefined, { restore, label: 'Back to coverage' });
  }

  function observe(row) {
    form.elements.url.value = row.url;
    form.elements.variant.value = row.variant ?? '';
    comparison.open = filters.open = true;
    clear();
    form.elements.observation.focus();
  }

  function explore(trigger, key, bucket, row) {
    const previous = result;
    const parent = back;
    const index = [...output.querySelectorAll('button')].indexOf(trigger);
    const { group, bot, client, search, field } = form.elements;
    const state = [group.value, bot.value, client.value, search.value];
    if (row) {
      if (previous.data.group === 'bot') { bot.value = row.key; group.value = 'ip'; }
      else { client.value = row.key; group.value = 'url'; }
      if (field.value === 'key') search.value = '';
    }
    async function restore() {
      [group.value, bot.value, client.value, search.value] = state;
      clear();
      result = previous;
      back = parent;
      await tick();
      output.querySelectorAll('button')[index]?.focus();
    }
    load(undefined, key, { label: 'Back to groups', restore }, bucket);
  }

  async function load(after, requestsFor, previous, bucket) {
    const inputs = form.elements;
    const query = { group: inputs.group.value, sort: inputs.sort.value, after, requestsFor };
    for (const key of ['verify', 'reveal', 'botsOnly', 'noindex']) query[key] = inputs[key].checked;
    if (inputs.search.value.trim()) Object.assign(query, { search: inputs.search.value.trim(), field: inputs.field.value });
    for (const key of ['bot', 'client', 'identity', 'status', 'outcome', 'from', 'until', 'source', 'url', 'variant', 'observation', 'observedAt', 'observedStatus']) {
      const input = inputs[key];
      if (!input.value.trim()) continue;
      if (input.type === 'number') query[key] = Number(input.value);
      else if (key === 'observedAt') query[key] = input.value + 'Z';
      else query[key] = input.value.trim();
    }
    if (overview) {
      if (!requestsFor && !bucket && (preferences.charts?.length ?? 1)) query.series = interval;
      if (paths.size) Object.assign(query, { urls: [...paths], separate: mode === 'separate' });
    }
    if (bucket) {
      Object.assign(query, { from: bucket.from, until: bucket.until, individual: true });
      if (bucket.url) query.urls = [bucket.url];
    }
    const focus = toolbar.contains(document.activeElement) || output.contains(document.activeElement) || previous;
    if (focus) title.focus();
    filters.open = false;
    clear();
    const request = reading = new AbortController();
    try {
      const data = await logRequest({ project, action: 'crawlers', query }, request.signal);
      if (request.signal.aborted) return;
      result = { data, query, bucket };
      back = previous;
      await tick();
      if (!focus && document.activeElement === title) output.querySelector('.log-export')?.scrollIntoView({ block: 'nearest' });
    } catch (reason) {
      if (!request.signal.aborted) { error = reason.message; back = previous; }
    } finally {
      if (reading === request) reading = null;
    }
  }

  function resetFilters() {
    const { group, sort } = form.elements;
    const state = [group.value, sort.value];
    form.reset();
    [group.value, sort.value] = state;
    load();
  }
</script>

{#snippet dropdown(label, name, values)}
  <label class="field"><span class="label">{label}</span>
    <select {name}>
      {#each Object.entries(values) as [value, text]}<option {value}>{text}</option>{/each}
    </select>
  </label>
{/snippet}

<form class="stack log-activity-form" bind:this={form} hidden={!options} onsubmit={event => { event.preventDefault(); load(); }}>
  <h2 tabindex="-1" bind:this={title}>{t(label)}</h2>
  <div class="log-query" bind:this={toolbar} oninput={() => { clear(); message = 'Select View activity to apply your changes.'; }}>
    {@render dropdown('Group by', 'group', groups)}
    {@render dropdown('Sort by', 'sort', sorts)}
    {@render dropdown('Search field', 'field', searchFields)}
    <label class="field"><span class="label">{t('Search all requests')}</span><input name="search" type="search" maxlength="256" placeholder={t('Search requests')}/></label>
    <details class="log-filters" bind:this={filters}>
      <summary>{t('Filters and privacy')}</summary>
      <div class="stack">
        <div class="log-options">
          <label class="field"><span class="label" data-zone-label="From (UTC)">{t('From (')}{zone})</span><input type="datetime-local" name="from" step="1"/></label>
          <label class="field"><span class="label" data-zone-label="Until (UTC, exclusive)">{t('Until (')}{zone}{t(', exclusive)')}</span><input type="datetime-local" name="until" step="1"/></label>
          <label class="field"><span class="label">{t('Crawler name')}</span><input name="bot" placeholder="Googlebot, @search" maxlength="1024"/></label>
          <label class="field"><span class="label">{t('IP identifier')}</span><input name="client" placeholder={t('All addresses')} maxlength="64"/></label>
          {@render dropdown('Current range check', 'identity', {'': 'All results', verified: 'verified', contradicted: 'contradicted', unverified: 'unverified', unknown: 'unknown'})}
          <label class="field"><span class="label">{t('HTTP status')}</span><input name="status" type="number" min="100" max="599" placeholder={t('All codes')}/></label>
          {@render dropdown('Outcome', 'outcome', outcomes)}
          <label class="field"><span class="label">{t('Source number')}</span><input name="source" type="number" min="1" placeholder={t('All files')}/></label>
        </div>
        <details bind:this={comparison}>
          <summary>{t('Compare a recorded URL with a separate observation')}</summary>
          <p class="muted">{t('Use a URL key and optional variant from a request. Enter the independently recorded time and status.')}</p>
          <div class="log-options">
            <label class="field"><span class="label">{t('URL key')}</span><input name="url" placeholder="url-…" maxlength="64"/></label>
            <label class="field"><span class="label">{t('Variant key')}</span><input name="variant" placeholder={t('All variants')} maxlength="24"/></label>
            {@render dropdown('Observation source', 'observation', {'': t('No comparison'), browser: 'Browser', audit: 'Website Audit'})}
            <label class="field"><span class="label">{t('Observed at (UTC)')}</span><input name="observedAt" type="datetime-local" step="1"/></label>
            <label class="field"><span class="label">{t('Observed status')}</span><input name="observedStatus" type="number" min="100" max="599"/></label>
          </div>
          <label><input name="noindex" type="checkbox"/> {t('Website Audit recorded noindex')}</label>
        </details>
        <p class="muted">{t('Combine names with @search, @training or @retrieval using commas.')}</p>
        <label><input type="checkbox" name="botsOnly"/> {t('Recognized crawlers only')}</label>
        <label><input type="checkbox" name="verify"/> {t('Allow downloading official IP lists, configured feeds and DNS checks of public crawler IPs')}</label>
        <label><input type="checkbox" name="reveal"/> {t('Show private IP addresses, request paths, destinations and filenames on this device')}</label>
      </div>
    </details>
    <div class="row">
      <button type="submit" class="button primary" disabled={!!reading}>{t('View activity')}</button>
      <button type="button" onclick={resetFilters}>{t('Clear filters')}</button>
    </div>
  </div>
  {#if paths.size}
    <div class="row">
      <span>{paths.size} {t('of 6 paths selected')}</span>
      <button type="button" onclick={() => { paths.clear(); load(); }}>{t('Clear selection')}</button>
      {#if !overview}<button type="button" onclick={compare}>{t('Compare in Overview')}</button>
      {:else}
        <label class="field"><span class="label">{t('Selection')}</span>
          <select value={mode} onchange={event => { mode = event.currentTarget.value; load(); }}>
            <option value="separate">{t('Separate paths')}</option><option value="combined">{t('Combined totals')}</option>
          </select>
        </label>
      {/if}
    </div>
  {/if}
  <div class="stack log-results" bind:this={output}>
    {#if back}<div class="row"><button type="button" onclick={back.restore}>{back.label}</button></div>{/if}
    {#if result}
      {const { data, query, bucket } = $derived(result)}
      <LogSummary {data} {query}>
        <LogExport {project} view="crawlers" {query} count={data.matchingGroups} label={t(label)}/>
        <LogCharts series={data.series} charts={preferences.charts} save={saveCharts} {explore} {interval} customize={overview && !back}
          changeInterval={value => { interval = value; load(); }}/>
      </LogSummary>
      <LogTable {data} view={options[2]} {paths} {overview} {explore} {observe}/>
      <LogPage {data} filename="crawler-activity.json" label="Next groups" next={after => load(after, query.requestsFor, back, bucket)}/>
    {:else if reading}<p role="status">{t('Reading activity…')}</p>
    {:else if error}<p role="alert">{error}</p>
    {:else if message}<p class="muted" role="status">{message}</p>{/if}
  </div>
</form>
