<script>
  import Icon from '../Icon.svelte';
  import { language, t } from '../../../workbench/locale.js';

  let { endpoint, query, total, busy, hidden, pdfAvailable } = $props();
  let exclusions = $state('');

  function href(kind, format, patterns) {
    const params = new URLSearchParams(query);
    params.set('export', kind);
    if (format) params.set('format', format);
    if (patterns) {
      for (const path of patterns.split(/\r?\n/)) if (path.trim()) params.append('exclude', path.trim());
    }
    return endpoint + '?' + params;
  }
</script>

<details id="crawl-exports" class="inventory-exports" {hidden} inert={busy}>
  <summary><Icon name="download" size={16}/> {t('Export')} <Icon name="chevronDown" size={15}/></summary>
  <div class="investigation-downloads">
    <strong class="inventory-export-range">{t(total === 1 ? 'Inventory export · {count} matching URL across all pages' : 'Inventory export · {count} matching URLs across all pages', { count: total.toLocaleString(language) })}</strong>
    <a class="investigation-download" href={href('inventory', 'xlsx')}>{t('Page inventory XLSX')}</a>
    {#await pdfAvailable then available}
      {#if available}<a class="investigation-download" href={href('inventory', 'pdf')}>{t('Page inventory PDF')}</a>{/if}
    {/await}
    <a id="crawl-inventory-csv" class="investigation-download" href={href('inventory')}>{t('Page inventory CSV')}</a>
    <a id="crawl-urls-csv" class="investigation-download" href={href('urls')}><Icon name="download" size={16}/> {t('URL rows CSV')}</a>
    <a id="crawl-broken-csv" class="investigation-download" href={href('broken-inlinks')}><Icon name="download" size={16}/> {t('HTTP error inlinks CSV')}</a>
    <label class="field">{t('Exclude sitemap paths, one pattern per line')}
      <textarea rows="2" placeholder="/private/**" aria-label={t('Exclude sitemap paths')} bind:value={exclusions}></textarea>
    </label>
    <a class="investigation-download" href={href('sitemap', null, exclusions)}>{t('XML sitemap ZIP')}</a>
    <a class="investigation-download" href={href('image-sitemap', null, exclusions)}>{t('Image sitemap ZIP')}</a>
    <small>{t('Uses filtered, verified pages on this origin. Image exports require verified image checks. See coverage.json for exclusions and gaps. No automatic upload.')}</small>
  </div>
</details>
