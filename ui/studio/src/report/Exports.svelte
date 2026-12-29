<script lang="ts">
  import { t } from '../../../workbench/locale.js';
  let { base, pdf, sheets, brand }: {
    base: string;
    pdf: Promise<boolean>;
    sheets: () => void;
    brand: (format: 'client-html' | 'pdf') => void;
  } = $props();
</script>

<li class="format-group">{t('Spreadsheets')}</li>
<li><button type="button" onclick={sheets}>Google Sheets</button></li>
<li><a href={base + '/export?format=xlsx'}>{t('Excel workbook')}</a></li>
<li><a href={base + '/export?format=repairs'}>{t('Repair tracker · Excel')}</a></li>
<li class="format-group">{t('Client reports')}</li>
<li><a href={base + '/export?format=client-html'}>{t('Client HTML')}</a></li>
<li><button type="button" onclick={() => brand('client-html')}>{t('Branded HTML')}</button></li>
{#await pdf then available}
  {#if available}
    <li><a href={base + '/export?format=pdf'}>{t('Client PDF')}</a></li>
    <li><button type="button" onclick={() => brand('pdf')}>{t('Branded PDF')}</button></li>
  {:else}
    <li class="report-download-hint">{t('Open Client HTML and print to save as PDF.')}</li>
  {/if}
{/await}
<li class="format-group">{t('Data and text')}</li>
{#each [['html', t('Offline HTML')], ['llm', t('AI-readable text')], ['json', 'JSON'], ['markdown', 'Markdown']] as [format, title]}
  <li><a href={base + '/export?format=' + format}>{title}</a></li>
{/each}

<style>
  .format-group {
    color: var(--muted);
    font-size: .79rem;
    padding: 8px 11px 3px;
  }
  .format-group:not(:first-child) { border-block-start: 1px solid var(--line); margin-block-start: 4px; }
</style>
