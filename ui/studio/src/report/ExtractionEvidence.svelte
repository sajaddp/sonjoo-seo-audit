<script>
  import { extractionStatus } from '../../../workbench/extraction-results.js';
  import { t } from '../../../workbench/locale.js';
  import DataTable from '../start/DataTable.svelte';

  let { entries } = $props();
</script>

{#snippet recorded(value)}
  <span class="url-detail-extraction-value">{value === '' ? t('(empty value)') : value}</span>
{/snippet}

<DataTable label={t('Recorded custom extraction')} headers={['Rule', 'Source', 'Outcome', 'Recorded values']}>
  {#each entries as entry}
    {const values = $derived(Array.isArray(entry.values) ? entry.values : [])}
    <tr>
      <td>{entry.name}</td>
      <td>{t(entry.source === 'rendered' ? 'Rendered HTML' : 'Original HTML')}</td>
      <td><div>
        {t(extractionStatus(entry.status))}
        {#if entry.message}<small class="url-detail-issue-stat">{entry.message}</small>{/if}
      </div></td>
      <td><div>
        {#if values.length === 1}
          {@render recorded(values[0])}
        {:else if values.length}
          <ol class="url-detail-extraction-values">
            {#each values as value}<li>{@render recorded(value)}</li>{/each}
          </ol>
        {:else}
          <span class="muted">{t('None recorded')}</span>
        {/if}
        {#if entry.truncated}<small class="url-detail-issue-stat">{t('Results limited')}</small>{/if}
      </div></td>
    </tr>
  {/each}
</DataTable>
