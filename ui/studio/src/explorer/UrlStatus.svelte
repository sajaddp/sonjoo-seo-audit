<script>
  import { t } from '../../../workbench/locale.js';
  import { indexabilityNames } from '../../../workbench/core.js';
  let { row, http = true, index = true, narrow = false } = $props();
  let code = $derived(row.status ?? row.finalStatus);
  let status = $derived(row.finalStatus ?? code);
</script>

{#if http}
  {#if code == null && narrow}
    <span class="inventory-no-reading" title={t('Not fetched')}><span aria-hidden="true">—</span><span class="sr-only">{t('Not fetched')}</span></span>
  {:else if code == null}
    <span class="pill">{t('Not fetched')}</span>
  {:else}
    <span class="pill {status >= 400 ? 'danger' : code >= 300 ? 'warning' : 'ok'}" dir="ltr"
      title={status === code ? undefined : t('Initial HTTP {code}, final HTTP {status}', { code, status })}>
      {status === code ? code : code + ' → ' + status}
    </span>
  {/if}
{/if}
{#if index && !(http && code == null && row.indexability === 'not-fetched')}
  <span class="investigation-indexability" data-kind={row.indexability ?? ''}>{indexabilityNames[row.indexability] ?? row.indexability ?? t('Unknown')}</span>
{/if}
