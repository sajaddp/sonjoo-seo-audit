<script>
  import { t } from '../../../workbench/locale.js';
  import DataTable from './DataTable.svelte';
  let { label, columns, rows, children } = $props();
  let start = $state(0);
  const page = $derived(rows.slice(start, start + 25));
  function go(index) {
    start = index;
  }
  $effect(() => { rows; start = 0; });
</script>

<div class="stack">
  {#if rows.length}
    <DataTable label={t(label)} columns={columns.map(name => t(name))}>
      {#each page as item}<tr>{@render children(item)}</tr>{/each}
    </DataTable>
  {:else}
    <p class="muted">{t('No matching results.')}</p>
  {/if}
  {#if rows.length > 25}
    <div class="row">
      <button type="button" class="button" disabled={!start} onclick={() => go(start - 25)}>{t('Previous')}</button>
      {start + 1}–{start + page.length} / {rows.length}
      <button type="button" class="button" disabled={start + page.length === rows.length} onclick={() => go(start + 25)}>{t('Next')}</button>
    </div>
  {/if}
</div>
