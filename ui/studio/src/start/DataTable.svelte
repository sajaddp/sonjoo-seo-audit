<script>
  import { t } from '../../../workbench/locale.js';
  let { label, headers = [], head, viewport = $bindable(), children } = $props();
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable tables must be keyboard accessible.) -->
<div bind:this={viewport} class="table-scroll" data-scroll-hint={t('Scroll for more columns →')} role="region" aria-label={label} tabindex="0">
  <table>
    <thead><tr>
      {#if head}{@render head()}{:else}{#each headers as header}<th scope="col">{t(header)}</th>{/each}{/if}
    </tr></thead>
    <tbody>{@render children()}</tbody>
  </table>
</div>
