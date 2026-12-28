<script>
  import { tick } from 'svelte';
  import { api } from '../../../workbench/core.js';
  import { contentEvidence, missingTerms } from '../../../workbench/search-insights.js';
  import { t } from '../../../workbench/locale.js';
  import Results from './Results.svelte';

  let { rows, page, metrics, titles, inventoryUrl, context, content } = $props();
  let filter = $state('');
  let url = $state('');
  let input = $state(), back = $state();
  const pages = $derived.by(() => {
    const groups = new Map();
    for (const row of rows) {
      if (!groups.has(row.url)) groups.set(row.url, []);
      groups.get(row.url).push(row);
    }
    return groups;
  });
  const matches = $derived([...pages.keys()].filter(value => value.toLowerCase().includes(filter.trim().toLowerCase())));
  const title = $derived(titles[url]);
  let sample = $state.raw(null);

  async function review(value) {
    url = value;
    if (url && content && context.architectureAvailable) {
      sample = api(context.base + '/crawl?' + new URLSearchParams({ view: 'search-content', url: inventoryUrl(url) || url }));
    }
    await tick();
    (url ? back : input)?.focus();
  }
</script>

{#snippet unavailable()}
  <p class="muted">{t('No recorded text for this URL. Enable “Save text for content analysis” on a new crawl of authorized pages.')}</p>
{/snippet}

<div hidden={!!url}>
  <input type="search" placeholder={t('Filter by URL')} aria-label={t('Filter by URL')} bind:value={filter} bind:this={input}/>
  <Results label="Landing pages" columns={['Page', 'Page title', 'Leading query', 'Impressions']} rows={matches}>
    {#snippet children(value)}
      <td><button type="button" class="button" onclick={() => review(value)}><bdi>{value}</bdi></button></td>
      <td><bdi>{titles[value] || t('Title unavailable')}</bdi></td><td><bdi>{pages.get(value)[0].query}</bdi></td><td>{pages.get(value)[0].impressions}</td>
    {/snippet}
  </Results>
</div>
{#if url}
  <div class="stack">
    <button type="button" class="button" bind:this={back} onclick={() => review('')}>{t('Back')}</button>
    {@render page(url)}
    <strong><bdi>{title || t('Title unavailable')}</bdi></strong>
    {#if !content}
      <p class="muted">{t('Queries are ordered by impressions for this page. Check whether missing words reflect an intent worth including. Synonyms may already cover it.')}</p>
      <Results label="Title review" columns={['Query', 'Words absent from title', 'Impressions', 'Clicks', 'CTR', 'Avg. position']} rows={pages.get(url)}>
        {#snippet children(row)}
          <td><bdi>{row.query}</bdi></td><td><bdi>{title ? missingTerms(row.query, title).join(' · ') || t('All terms present') : '—'}</bdi></td>
          {@render metrics(row)}
        {/snippet}
      </Results>
    {:else if !context.architectureAvailable}
      {@render unavailable()}
    {:else}
      {#await sample}
        <p class="muted">{t('Loading…')}</p>
      {:then data}
        {#if !data?.body?.trim() || data.bodyMethod !== 'visible-blocks'}
          {@render unavailable()}
        {:else}
          <p class="muted">{t('Review exact word matches in the captured text and up to three matching headings. Check synonyms before expanding a page. With no matches, the excerpt shows the start.')}</p>
          <Results label="Content gaps" columns={['Query', 'Impressions', 'Coverage', 'Headings', 'Excerpt']} rows={pages.get(url)}>
            {#snippet children(row)}
              {const evidence = $derived(contentEvidence(row.query, data))}
              <td><bdi>{row.query}</bdi></td><td>{row.impressions}</td>
              <td>
                {#if evidence.limited}<strong>{t('Partial sample')}</strong>{/if}
                <div>{t('Word matches')} · {evidence.hits}</div>
                {#if evidence.absent.length}<div>{t('Missing words')} · <bdi>{evidence.absent.join(' · ')}</bdi></div>
                {:else if evidence.hits <= 1}{t('Little coverage')}{/if}
              </td>
              <td><bdi>{evidence.headings.slice(0, 3).join(' · ') || t('No matching headings')}</bdi></td>
              <td><bdi>{evidence.excerpt}</bdi></td>
            {/snippet}
          </Results>
        {/if}
      {:catch error}<p role="alert">{error.message}</p>{/await}
    {/if}
  </div>
{/if}
