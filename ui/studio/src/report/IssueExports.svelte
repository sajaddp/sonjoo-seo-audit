<script>
  import { t } from '../../../workbench/locale.js';
  import { menu } from './menu.js';
  let { context, id, type } = $props();
  const href = format => context.base + '/export?' + new URLSearchParams({format,ruleId:id});
</script>

<details class="report-downloads" {@attach menu}>
  <summary class="button">{t('Export')} {type.toLowerCase()}</summary>
  <ul class="report-download-menu">
    <li><a href={href('xlsx')}>{type} {t('Excel workbook')}</a></li>
    {#if id === 'links-broken-internal' && context.architectureAvailable}
      <li><a href={context.base + '/crawl?export=broken-inlinks'}>{t('All broken inlinks CSV')}</a></li>
    {/if}
    {#await context.pdfAvailable then available}
      {#if available}<li><a href={href('pdf')}>{type} PDF</a></li>{/if}
    {/await}
  </ul>
</details>
