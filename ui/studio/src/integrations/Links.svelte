<script>
  import { tick } from 'svelte';
  import { api, urlDetailHref } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import Results from './Results.svelte';

  let { rows, page, inventoryUrl, context } = $props();
  let filter = $state('');
  let selected = $state.raw(null);
  let lookup = $state.raw(null);
  let back = $state(), opener = $state();
  const term = $derived(filter.trim().toLowerCase());
  const matches = $derived(rows.filter(r => r.query.toLowerCase().includes(term) || r.url.toLowerCase().includes(term)));

  async function find(row, trigger) {
    opener = trigger;
    selected = row;
    const url = inventoryUrl(row.url) || row.url;
    lookup = api(context.base + '/crawl?' + new URLSearchParams({ view: 'search-links', url, phrase: row.query }));
    await tick();
    back?.focus();
  }
</script>

{#snippet passages(label, items)}
  <Results {label} columns={['Source URL', 'Passage']} rows={items}>
    {#snippet children([source, hit])}
      <td><a href={urlDetailHref(source, 'search-console')}><bdi>{source}</bdi></a></td>
      <td><bdi>{hit.before}<mark>{hit.anchor}</mark>{hit.after}</bdi>
        {#if hit.partial}<div class="muted">{t('Partial sample')}</div>{/if}
      </td>
    {/snippet}
  </Results>
{/snippet}

{#if context.architectureAvailable}
  <div class="stack" hidden={!!selected}>
    <p class="muted">{t('Choose a query to find its exact wording on other indexable pages in this crawl.')}</p>
    <input type="search" placeholder={t('Filter by query or URL')} aria-label={t('Filter by query or URL')} bind:value={filter}/>
    <Results label="Internal links" columns={['Query', 'Destination', 'Impressions']} rows={matches}>
      {#snippet children(row)}
        <td><button type="button" class="button" onclick={event => find(row, event.currentTarget)}><bdi>{row.query}</bdi></button></td>
        <td>{@render page(row.url)}</td><td>{row.impressions}</td>
      {/snippet}
    </Results>
  </div>
  {#if selected}
    <div class="stack">
      <button type="button" class="button" onclick={async () => { selected = null; await tick(); opener.focus(); }} bind:this={back}>{t('Back')}</button>
      <strong>{t('Query')} · <bdi>{selected.query}</bdi></strong>
      <div>{t('Destination')} · {@render page(selected.url)}</div>
      <div class="stack" aria-live="polite">
        {#await lookup}
          <p class="muted">{t('Loading…')}</p>
        {:then data}
          {#if !data.eligible}<p class="muted">{t('This destination was not confirmed indexable in this crawl.')}</p>
          {:else if !data.sampled}<p class="muted">{t('No other indexable pages with saved text. Enable “Save text for content analysis” on your next crawl.')}</p>
          {:else}
            {const entries = $derived(Object.entries(data.matches))}
            {const suggestions = $derived(entries.filter(([, item]) => !item.linked))}
            {const linked = $derived(entries.filter(([, item]) => item.linked))}
            <p class="muted">{t('This destination appeared for the highlighted phrase on Google. Link it where readers need more detail. Check the live page first.')}</p>
            <strong>{t('No link recorded')} · {suggestions.length}</strong>
            {#if data.truncated}<p class="muted">{t('Only the first 100 matching pages are shown.')}</p>{/if}
            {#if suggestions.length}{@render passages('Link suggestions', suggestions)}
            {:else}<p class="muted">{t('No new link suggestions in the saved text.')}</p>{/if}
            {#if linked.length}
              <details><summary>{t('Already linked')} · {linked.length}</summary>{@render passages('Already linked', linked)}</details>
            {/if}
          {/if}
        {:catch error}<p role="alert">{error.message}</p>{/await}
      </div>
    </div>
  {/if}
{:else}<p class="muted">{t('Choose a crawl with saved page text to find internal links.')}</p>{/if}
