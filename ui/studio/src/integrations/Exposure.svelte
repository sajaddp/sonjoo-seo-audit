<script>
  import { t } from '../../../workbench/locale.js';
  import { safeAddress } from '../../../workbench/core.js';
  import Results from './Results.svelte';

  let { pages, score, affected, driving, limited } = $props();
  let url = $state('');
  const queries = raw => driving.get(safeAddress(raw)?.split('#')[0]);
</script>

<summary>{t('Matched pages')} · {pages.length} / {affected ?? '—'} · {score.clicks} {t('Clicks')} · {score.impressions} {t('Impressions')}</summary>
<div class="stack google-insights">
  {#if url}
    <button type="button" class="button" onclick={() => url = ''}>{t('Back')}</button><bdi>{url}</bdi>
    {#if limited}<p class="muted">{t('Only the first 20,000 query and page pairs are included.')}</p>{/if}
    <Results label="Queries" columns={['Query', 'Impressions', 'Clicks', 'CTR', 'Avg. position']} rows={queries(url)}>
      {#snippet children(row)}
        <td><bdi>{row.query}</bdi></td><td>{row.impressions}</td><td>{row.clicks}</td>
        <td>{row.ctr == null ? '—' : (100 * row.ctr).toFixed(2) + '%'}</td><td>{row.position.toFixed(2)}</td>
      {/snippet}
    </Results>
  {:else}
    <Results label="Matched pages" columns={['Page', 'Clicks', 'Impressions']} rows={pages}>
      {#snippet children(row)}
        <td><div><bdi>{row[1]}</bdi>
          {#if queries(row[5])}<button type="button" class="button" onclick={() => url = row[5]}>{t('Queries')}</button>
          {:else}<p class="muted">{t('No query data for this period.')}</p>{/if}
        </div></td><td>{row[6]}</td><td>{row[7]}</td>
      {/snippet}
    </Results>
  {/if}
</div>
