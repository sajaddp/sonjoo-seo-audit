<script>
  import { t } from '../../../workbench/locale.js';
  import { post, selectionRows } from '../../../workbench/enrichment.js';

  let { endpoint, selection, importRows } = $props();
  let input = $state('');
  let busy = $state(false);
  let message = $state('');

  async function load() {
    busy = true;
    try { input = (await selectionRows(endpoint, selection, 50)).rows.map(r => r.url).join('\n'); }
    catch (error) { message = error.message; }
    finally { busy = false; }
  }

  async function query() {
    busy = true;
    try {
      const urls = [...new Set(input.trim().split(/\s+/))];
      const data = await post({ action: 'backlinks', urls });
      const csv = [
        'url,backlinks,referringDomains,trustFlow',
        ...data.map(row => row.map(v => '"' + String(v ?? '').replaceAll('"', '""') + '"').join(',')),
      ].join('\n');
      importRows(csv);
      message = 'Review the preview below. Blank cells are unavailable. Import to save these observations.';
    } catch (error) { message = error.message; }
    finally { busy = false; }
  }
</script>

<summary>{t('Backlink metrics')}</summary>
<p>{t('Import a CSV from any provider below. Record the provider and scope as the source. Optional Majestic Fresh lookup sends up to 50 URLs and consumes API units.')}</p>
<label class="field">{t('Review public URLs for page-level metrics')}<textarea rows="4" placeholder={t('One public URL per line')} bind:value={input} disabled={busy}></textarea></label>
<div class="row">
  <button type="button" disabled={busy} onclick={load}>{t('Load first 50 filtered URLs')}</button>
  <button type="button" disabled={busy} onclick={query}>{t('Send URLs to Majestic')}</button>
</div>
<p role="status">{message}</p>
