<script>
  import { safeAddress, urlDetailHref } from '../../../workbench/core.js';
  import { queryRows } from '../../../workbench/search-insights.js';
  import { t } from '../../../workbench/locale.js';
  import Results from './Results.svelte';
  import Review from './Review.svelte';
  import Ctr from './Ctr.svelte';
  import Changes from './Changes.svelte';
  import Links from './Links.svelte';

  let { performance, context } = $props();
  const queries = $derived(performance.queries);
  const rows = $derived(queryRows(queries.byQuery));
  const views = $derived([
    ...(rows.length ? ['Ranking opportunities', 'Title review', 'CTR by position', 'Content gaps', 'Internal links'] : []),
    ...(queries.comparison ? ['Query changes'] : []),
  ]);
  let active = $state(false);
  let choice = $state(0);
  let from = $state(4);
  let to = $state(15);
  let minimum = $state(100);
  let order = $state('desc');
  const matched = $derived.by(() => {
    const result = new Map();
    for (const [status, url, , , , raw] of performance.rows) {
      if (status === 'matched') result.set(safeAddress(raw)?.split('#')[0], url);
      if (status === 'matched' || status === 'missing') result.set(url, url);
    }
    return result;
  });
  const inventoryUrl = url => matched.get(url) || (queries.titles[url] != null && url);
  const matches = $derived.by(() => {
    const selected = rows.filter(r => r.position >= from && r.position <= to && r.impressions >= minimum);
    return order === 'asc' ? selected.reverse() : selected;
  });
</script>

{#snippet page(url)}
  {const target = $derived(inventoryUrl(url))}
  {const href = $derived(target && (context.architectureAvailable ? urlDetailHref(target, 'search-console') : !context.result.run?.crawl && '#fix-queue'))}
  {#if href}<a {href}><bdi>{url}</bdi></a>{:else}<bdi>{url}</bdi>{/if}
{/snippet}

{#snippet metrics(row)}
  <td>{row.impressions}</td><td>{row.clicks}</td><td>{row.ctr == null ? '—' : (100 * row.ctr).toFixed(2) + '%'}</td><td>{row.position.toFixed(2)}</td>
{/snippet}

{#if views.length}
  <details class="google-insights" ontoggle={event => { if (event.currentTarget.open) active = true; }}>
    <summary>{t('Query analysis')}</summary>
    <p class="muted">{t('Google may omit queries. Page totals are measured separately.')}</p>
    {#if queries.truncated}<p class="muted">{t('Only the first 20,000 query and page pairs are included.')}</p>{/if}
    <label class="field">{t('Analysis')}<select bind:value={choice}>{#each views as view, i}<option value={i}>{t(view)}</option>{/each}</select></label>
    <div>
      {#if active}
        {const view = $derived(views[choice])}
        {#if view === 'Ranking opportunities'}
          <div class="stack">
            <div class="row">
              <label class="field">{t('Position from')}<input type="number" bind:value={from} min="1" step="any" required/></label>
              <label class="field">{t('Position to')}<input type="number" bind:value={to} min="1" step="any" required/></label>
              <label class="field">{t('Minimum impressions')}<input type="number" bind:value={minimum} min="1" step="1" required/></label>
              <label class="field">{t('Sort by')}<select bind:value={order}><option value="desc">{t('Most impressions')}</option><option value="asc">{t('Fewest impressions')}</option></select></label>
            </div>
            <div aria-live="polite">
              {#if from >= 1 && to >= from && minimum >= 1 && Number.isInteger(minimum)}
                <Results label={view} columns={['Query', 'Page', 'Impressions', 'Clicks', 'CTR', 'Avg. position']} rows={matches}>
                  {#snippet children(row)}<td><bdi>{row.query}</bdi></td><td>{@render page(row.url)}</td>{@render metrics(row)}{/snippet}
                </Results>
              {:else}<p class="muted">{t('Check the position range and minimum impressions.')}</p>{/if}
            </div>
          </div>
        {:else if view === 'CTR by position'}
          <Ctr {performance} {rows} {page} {metrics}/>
        {:else if view === 'Internal links'}
          <Links {rows} {page} {inventoryUrl} {context}/>
        {:else if view === 'Query changes'}
          <Changes {queries} {page}/>
        {:else}
          {#key view}<Review {rows} {page} {metrics} titles={queries.titles} {inventoryUrl} {context} content={view === 'Content gaps'}/>{/key}
        {/if}
      {/if}
    </div>
  </details>
{:else}
  <p class="muted">{t('No query data for this period.')}</p>
{/if}
