<script>
  import { onMount, tick } from 'svelte';
  import { api } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { quantity } from './coverage.js';
  import { focusItem } from './comparison.js';
  import DataTable from '../start/DataTable.svelte';

  let { label, help, endpoint, query, controls, headers, children, review, changes } = $props();
  let pager, output, detail = $state();
  let selected = $state.raw(null);
  let data = $state.raw(null);
  let status = $state('');
  let failed = $state(false);
  let offset = $state(0);
  let active;
  const limit = 25;
  const end = $derived(offset + (data?.rows.length ?? 0));
  const values = {};

  onMount(() => {
    load(0);
    return () => active?.abort();
  });

  async function inspect(row, button) {
    selected = { row, button };
    await tick();
    focusItem(detail?.querySelector('h3'), 'start');
  }

  async function load(start) {
    active?.abort();
    active = new AbortController();
    const { signal } = active;
    const params = new URLSearchParams(query);
    for (const [key, , options] of controls) params.set(key, values[key] ?? Object.keys(options)[0]);
    params.set('offset', start);
    const paging = pager?.contains(document.activeElement);
    selected = data = null;
    status = t('Comparing saved evidence…');
    offset = start;
    failed = false;
    try {
      const result = await api(endpoint + '?' + params, { signal });
      if (signal.aborted) return;
      if (result.available === false) {
        status = t('One report lacks individual URL findings. Compare the rule summaries below.');
        return;
      }
      data = result;
      status = data.total
        ? t('{start}–{end} of {total}', { start: quantity(offset + 1), end: quantity(end), total: quantity(data.total) })
        : t('No matches. Choose another filter or baseline.');
      await tick();
      if (paging && document.activeElement === document.body) focusItem(output.querySelector('.table-scroll'));
    } catch (error) {
      if (signal.aborted) return;
      status = t('Could not compare the saved evidence.') + ' ' + error.message;
      failed = true;
    }
  }
</script>

<div class="investigation-stack comparison-results">
  <p class="muted">{t(help)}</p>
  {#if changes && data?.counts}
    <div class="row finding-totals">
      {#each Object.entries(changes) as [key, title]}
        {#if data.counts[key] || ['new','persistent','resolved'].includes(key)}
          <span>{t(title)} <strong>{quantity(data.counts[key])}</strong></span>
        {/if}
      {/each}
    </div>
  {/if}
  <div class="investigation-picker">
    {#each controls as [name, title, choices]}
      <div class="field investigation-field">
        <label for={'compare-' + name}>{t(title)}</label>
        <select id={'compare-' + name} {name} onchange={event => { values[name] = event.currentTarget.value; load(0); }}>
          {#each Object.entries(choices) as [key, option]}<option value={key}>{t(option)}</option>{/each}
        </select>
      </div>
    {/each}
  </div>
  <p role="status" class="investigation-result-status">{status}</p>
  <div class="comparison-rows" bind:this={output}>
    {#if failed}
      <button type="button" onclick={() => load(offset)}>{t('Retry')}</button>
    {:else if data?.rows.length}
      <DataTable {headers} {label}>
        {#each data.rows as row}<tr>{@render children(row, inspect)}</tr>{/each}
      </DataTable>
    {/if}
  </div>
  <div class="investigation-picker" bind:this={pager} hidden={!data || data.total <= limit}>
    <button type="button" disabled={!offset} onclick={() => load(offset - limit)}>{t('Previous')}</button>
    <button type="button" disabled={!data || end >= data.total} onclick={() => load(offset + limit)}>{t('Next')}</button>
  </div>
  {#if review}
    <div class="comparison-detail" bind:this={detail}>
      {#if selected}
        {#key selected}
          {@render review(selected.row, selected.button)}
        {/key}
      {/if}
    </div>
  {/if}
</div>
