<script>
  import { el } from '../../../workbench/core.js';
  import { logRequest } from '../../../workbench/logs.js';
  import { t } from '../../../workbench/locale.js';
  import { sheetDialog } from '../../../workbench/sheets.js';

  let { project, view, query, count, label } = $props();
  const selection = $derived({ project, view, query });
  const hasPaths = $derived(view === 'coverage' || query.individual || query.requestsFor || ['url', 'variant', 'event'].includes(query.group));
  const rows = $derived(count.toLocaleString() + (count === 1 ? ' row' : ' rows'));
  let excelPaths = $state(false);
  let controller = $state();
  let feedback = $state('');
  let pickerUnavailable = false;

  function sheets() {
    sheetDialog({
      label, hasPaths, description: label + ' · ' + rows + ' across all pages with the current filters.',
      prepare: (title, includePaths, signal) => logRequest({ action: 'export', format: 'preview', ...selection, title, includePaths }, signal),
    });
  }

  async function download(format) {
    const includePaths = format === 'xlsx' && excelPaths;
    excelPaths = false;
    controller = new AbortController();
    const { signal } = controller;
    feedback = 'Preparing export…';
    try {
      const name = 'sonjoo-logs.' + format;
      let handle;
      if (!pickerUnavailable && typeof window.showSaveFilePicker === 'function') {
        try {
          handle = await window.showSaveFilePicker({ suggestedName: name });
        } catch (error) {
          if (!['NotAllowedError', 'NotSupportedError', 'SecurityError'].includes(error.name)) throw error;
          pickerUnavailable = true;
          feedback = 'File picker unavailable. Choose Download again to use browser downloads.' +
            (includePaths ? ' Select Include hosts and paths again if needed.' : '');
          return;
        }
      }
      const response = await fetch('/api/logs', { signal, method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ action: 'export', format, ...selection, includePaths }) });
      if (!response.ok) throw new Error((await response.json()).error.message);
      if (handle) await response.body.pipeTo(await handle.createWritable(), { signal });
      else {
        const href = URL.createObjectURL(await response.blob());
        el('a', { href, download: name }).click();
        setTimeout(() => URL.revokeObjectURL(href), 10000);
      }
      feedback = 'Report ready.';
    } catch (error) {
      feedback = signal.aborted || error.name === 'AbortError' ? 'Cancelled.' : error.message;
    } finally { controller = null; }
  }
</script>

{#if count}
  <div class="stack">
    <div class="row">
      <div class="row log-export" inert={!!controller}>
        <strong>{t('Export all')} {rows}</strong>
        <button type="button" class="primary" onclick={sheets}>Google Sheets</button>
        <button type="button" onclick={() => download('csv')}>{t('Download CSV')}</button>
        <button type="button" onclick={() => download('xlsx')}>{t('Download Excel')}</button>
      </div>
      {#if controller}<button type="button" onclick={() => controller.abort()}>{t('Cancel export')}</button>{/if}
      <span role="status">{feedback}</span>
    </div>
    {#if hasPaths}
      <label><input type="checkbox" autocomplete="off" bind:checked={excelPaths}/> {t('Include hosts and paths in this Excel download (no query strings)')}</label>
    {/if}
  </div>
{/if}
