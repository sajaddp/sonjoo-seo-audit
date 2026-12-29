<script>
  import { t } from '../../../workbench/locale.js';
  import { measurementValue } from './comparison.js';
  import EvidenceDisclosure from './EvidenceDisclosure.svelte';
  import PagedTable from './PagedTable.svelte';

  let { settings } = $props();
  const label = t('Measurement differences');
</script>

{#if settings?.length}
  <EvidenceDisclosure {label} size={settings.length} detail={false} expanded>
    <PagedTable {label} rows={settings} headers={['Setting', 'Previous', 'Current']}>
      {#snippet children({ option, previous, current })}
        <td>{t(option === 'crawl mode' ? 'Audit scope' : option)}</td>
        <td>{measurementValue(option, previous)}</td>
        <td>{measurementValue(option, current)}</td>
      {/snippet}
    </PagedTable>
  </EvidenceDisclosure>
{/if}
