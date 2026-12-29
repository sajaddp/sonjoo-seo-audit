<script>
  import { tick } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { quantity } from './coverage.js';
  import { focusItem } from './comparison.js';
  import DataTable from '../start/DataTable.svelte';

  let { label, headers, rows, children } = $props();
  let end = $state(50);
  let container = $state();
  async function more(event) {
    const focused = document.activeElement === event.currentTarget;
    const first = end + 1;
    end += 50;
    await tick();
    if (focused) focusItem(container?.querySelector('tbody > tr:nth-child(' + first + ')'));
  }
</script>

{#if rows.length}
  <div class="investigation-paged-table" bind:this={container}>
    <DataTable {headers} {label}>
      {#each rows.slice(0, end) as row}
        <tr tabindex="-1">{@render children(row)}</tr>
      {/each}
    </DataTable>
    {#if end < rows.length}
      <button type="button" onclick={more}>{t('Show more ({count} remaining)', { count: quantity(rows.length - end) })}</button>
    {/if}
  </div>
{:else}
  <p class="investigation-empty muted">{t('No entries recorded.')}</p>
{/if}
