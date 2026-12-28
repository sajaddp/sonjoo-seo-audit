<script>
  import { t } from '../../../workbench/locale.js';

  let { context, rule = null } = $props();
  let host = $state();
  let open = $state(false);
</script>

<details class={rule ? '' : 'report-disclosure'} bind:this={host} bind:open>
  <summary>{t(rule ? 'Affected page history' : 'Score and coverage history')}</summary>
  {#if open}
    {#await import('./HistoryPanel.svelte')}
      <p role="status">{t('Loading…')}</p>
    {:then { default: HistoryPanel }}
      <HistoryPanel {context} {host} {rule}/>
    {:catch error}
      <p role="alert">{error.message}</p>
    {/await}
  {/if}
</details>
