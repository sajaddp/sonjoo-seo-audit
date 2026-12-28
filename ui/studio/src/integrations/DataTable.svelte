<script>
  import { t } from '../../../workbench/locale.js';
  let { label, columns, children, tableClass = undefined, style = undefined } = $props();
  let region = $state();
  export function focus() { region.focus(); }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable tables must be keyboard accessible.) -->
<div bind:this={region} class={["table-scroll", style]} data-scroll-hint={t('Scroll for more columns →')} role="region" aria-label={label} tabindex="0">
  <table class={tableClass}>
    <thead><tr>{#each columns as name}<th scope="col">{name}</th>{/each}</tr></thead>
    <tbody>{@render children()}</tbody>
  </table>
</div>
