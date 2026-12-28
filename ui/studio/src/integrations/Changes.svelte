<script>
  import { tick } from 'svelte';
  import { compareQueries } from '../../../workbench/search-insights.js';
  import { t } from '../../../workbench/locale.js';
  import Results from './Results.svelte';

  let { queries, page } = $props();
  let selected = $state.raw(null);
  let filter = $state('');
  let input = $state(), back = $state();
  const period = $derived(queries.comparison.period);
  const comparisons = $derived(compareQueries(queries));
  const matches = $derived(comparisons.filter(r => r.query.toLowerCase().includes(filter.trim().toLowerCase())));
  const columns = ['Clicks', 'Impressions', 'CTR', 'Avg. position'];
  function format(row, key) {
    if (!row || (!row.impressions && ['ctr', 'position'].includes(key))) return '—';
    if (key === 'ctr') return row.ctr == null ? '—' : (100 * row.ctr).toFixed(2) + '%';
    return key === 'position' ? row.position.toFixed(2) : row[key];
  }
  async function select(row) {
    selected = row;
    await tick();
    (row ? back : input).focus();
  }
</script>

{#snippet changes({ before, after })}
  {#each ['clicks', 'impressions', 'ctr', 'position'] as key}
    {const count = $derived(key === 'clicks' || key === 'impressions')}
    {const delta = $derived(before && after && (count || before.impressions && after.impressions) ? (after[key] - before[key]) * (key === 'ctr' ? 100 : 1) : null)}
    <td>
      <bdi dir="ltr">{format(before, key)} → {format(after, key)}</bdi>
      {#if delta != null}<div><bdi>{delta > 0 ? '+' : ''}{delta.toFixed(count ? 0 : 2)}{key === 'ctr' ? ' pp' : ''}</bdi></div>{/if}
    </td>
  {/each}
{/snippet}

<div class="stack">
  <strong>{t('Earlier period')} · <bdi>{period.start} – {period.end} PT</bdi></strong>
  <p class="muted">{t('Earlier → selected period. Compare equal durations. A dash means unavailable. A higher position number is worse.')}</p>
  <p class="muted">{t('Site clicks use property totals. A URL shift means one measured page lost clicks while another gained. Select a query to compare pages.')}</p>
  {#if queries.comparison.truncated}<p class="muted">{t('Results may be truncated at 20,000 rows.')}</p>{/if}
  {#if selected}
    <div class="row"><button type="button" class="button" onclick={() => select(null)} bind:this={back}>{t('Back')}</button><bdi>{selected.query}</bdi></div>
    <Results label="Landing pages" columns={['Page', ...columns]} rows={selected.pages}>
      {#snippet children(row)}<td>{@render page(row.url)}</td>{@render changes(row)}{/snippet}
    </Results>
  {:else}
    <label class="field">{t('Query')}<input type="search" bind:this={input} bind:value={filter}/></label>
    <Results label="Query changes" columns={['Query', 'Site clicks', ...columns]} rows={matches}>
      {#snippet children(row)}
        <td><button class="button" type="button" onclick={() => select(row)}><bdi>{row.query}</bdi></button></td>
        <td>{t(row.delta == null ? 'Missing period' : row.delta < 0 ? 'Site decline' : 'No click decline')}{#if row.shift}<div>{t('URL shift')}</div>{/if}</td>
        {@render changes(row)}
      {/snippet}
    </Results>
  {/if}
</div>
