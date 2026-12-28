<script>
  import { t } from '../../../workbench/locale.js';
  let { label, headers, children } = $props();
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable tables must be keyboard accessible.) -->
<div class="table-scroll" data-scroll-hint={t('Scroll for more columns →')} role="region" aria-label={label} tabindex="0">
  <table>
    <thead><tr>{#each headers as header}<th scope="col">{t(header)}</th>{/each}</tr></thead>
    <tbody>{@render children()}</tbody>
  </table>
</div>
