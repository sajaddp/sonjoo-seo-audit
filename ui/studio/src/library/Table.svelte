<script>
  import { t } from '../../../workbench/locale.js';
  let { title, headings, type = '', children } = $props();
</script>
<!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable tables must be keyboard accessible.) -->
<div class="table-scroll lib-table-wrap" role="region" aria-label={t('{label} scroll area', {label:title})} tabindex="0">
  <table class={['lib-table', type]} aria-label={title}>
    <thead><tr>{#each headings as [name,style]}<th scope="col" class={style}>{t(name)}</th>{/each}</tr></thead>
    <tbody>{@render children()}</tbody>
  </table>
</div>
