<script>
  import { t } from '../../../workbench/locale.js';
  import { indexabilityNames } from '../../../workbench/core.js';
  let { row, http = true, index = true } = $props();
  let code = $derived(row.status ?? row.finalStatus);
  let status = $derived(row.finalStatus ?? code);
</script>

{#if http}
  {#if code == null}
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
