<script>
  import { tick } from 'svelte';
  import Icon from '../Icon.svelte';
  import DataTable from '../start/DataTable.svelte';
  import { t, language } from '../../../workbench/locale.js';
  import { discoveryNames } from '../../../workbench/inventory.js';
  let { coverage, mode, invalidRows = [] } = $props();
  let discovery = $derived(coverage?.discovery);
  let enabled = $derived([
    ...['sitemap', 'javascript'].filter(value => discovery?.[value]?.enabled === true),
    ...['gsc', 'ga4'].filter(source => discovery?.bySource?.[source]?.eligible > 0),
  ]);
  let scope = $derived({ sitemap: 'XML sitemap', list: 'Submitted URLs', linked: 'Linked pages' }[mode] ?? 'Unknown');
  let shown = $state(50);
  let invalid = $state();
  const number = new Intl.NumberFormat(language);
  const quantity = value => Number.isFinite(value) ? number.format(value) : '—';

  async function more() {
    const index = shown;
    shown += 50;
    await tick();
    const first = invalid.querySelectorAll('tbody tr')[index];
    if (first) {
      first.tabIndex = -1;
      first.focus();
    }
  }
</script>

<div class="investigation-scope">
  <dl class="investigation-scope-values">
    {#each [['Crawl scope', t(scope)], ['Pages checked', quantity(coverage?.measured)], ['Pages attempted', quantity(coverage?.attempted)],
      ['In-scope pages not fetched', quantity(coverage?.notFetched)]] as [key, value]}
      <div><dt>{t(key)}</dt><dd>{value}</dd></div>
    {/each}
  </dl>
  <p class="muted investigation-coverage-note">{t('The URL inventory can include discovered URLs outside the checked scope.')}</p>
  {#if coverage?.resourceMismatches?.length}
    <details>
      <summary>{t('Resource MIME mismatches')}</summary>
      <p class="muted">{t('Crawl sample of up to 24 resources and five referring paths each. Resources with hidden queries are excluded.')}</p>
      <DataTable label={t('Resource MIME mismatches')} headers={['Requested', 'Final URL', 'Expected', 'Received', 'Referring pages']}>
        {#each coverage.resourceMismatches as row}
          <tr>
            <td dir="ltr">{row.requestedUrl ?? row.url}</td><td dir="ltr">{row.url}</td>
            <td>{row.expectedType ?? '—'}</td><td>{row.contentType ?? '—'}</td><td>{row.pages.join(' · ') || t('See page details')}</td>
          </tr>
        {/each}
      </DataTable>
    </details>
  {/if}
</div>
{#if enabled.length}
  <div>
    <DataTable label={t('URL discovery coverage')} headers={['Discovery coverage', 'Eligible', 'Measured', 'Unmeasured']}>
      {#each [['Unique URLs', discovery], ...enabled.map(value => [discoveryNames[value], discovery.bySource?.[value]])] as [name, counts]}
        <tr><td>{t(name)}</td><td>{quantity(counts?.eligible)}</td><td>{quantity(counts?.measured)}</td><td>{quantity(counts?.unmeasured)}</td></tr>
      {/each}
    </DataTable>
    {#if discovery.sitemap?.enabled && !discovery.sitemap.complete}
      <p class="muted investigation-coverage-note">{t('XML sitemap discovery was incomplete. Some sitemap URLs may be missing from the inventory.')}</p>
    {/if}
    {#if discovery.javascript?.pagesUnmeasured > 0}
      <p class="muted investigation-coverage-note">{t('JavaScript discovery was unavailable on {count} eligible pages.', { count: quantity(discovery.javascript.pagesUnmeasured) })}</p>
    {/if}
  </div>
{/if}
{#if invalidRows?.length}
  <details class="investigation-disclosure" id="crawl-invalid" bind:this={invalid}>
    <summary><span>{t('Invalid input rows')} ({quantity(invalidRows.length)})</span><Icon name="chevronDown" size={15}/></summary>
    <div class="investigation-disclosure-body">
      <div class="investigation-paged-table">
        <DataTable label={t('Invalid input rows')} headers={['Row', 'Submitted value', 'Reason']}>
          {#each invalidRows.slice(0, shown) as row}
            <tr><td>{row.row}</td><td dir="auto">{row.value || t('(empty)')}</td><td>{row.reason}</td></tr>
          {/each}
        </DataTable>
        {#if shown < invalidRows.length}
          <button type="button" onclick={more}>{t('Show more ({count} remaining)', { count: quantity(invalidRows.length - shown) })}</button>
        {/if}
      </div>
    </div>
  </details>
{/if}
