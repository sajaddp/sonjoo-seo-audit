<script>
  import { onDestroy, tick } from 'svelte';
  import { api, urlDetailHref } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';

  let { context, rule, from } = $props();
  const labels = { all: t('All affected pages'), indexable: t('Indexable'), 'non-indexable': t('Non-indexable'), unknown: t('Unknown') };
  const limit = 10;
  let group = $state('all'), offset = $state(0), data = $state.raw(), error = $state(''), loading = $state(false);
  let request, retry;
  let list = $state(), pagination = $state();
  onDestroy(() => request?.abort());

  function endpoint(bucket) {
    return context.base + '/crawl?' + new URLSearchParams({ view: 'reach', ruleId: rule, reachGroup: bucket });
  }

  async function load(bucket, start) {
    if (loading) return;
    loading = true;
    error = '';
    request = new AbortController();
    try {
      data = await api(endpoint(bucket) + '&limit=' + limit + '&offset=' + start, { signal: request.signal });
      const paging = pagination?.contains(document.activeElement);
      group = bucket;
      offset = start;
      await tick();
      if (paging) list?.focus();
    } catch (e) {
      retry = () => load(bucket, start);
      error = t(e.message);
    } finally {
      loading = false;
    }
  }
</script>

<details class="report-disclosure reach" ontoggle={event => event.currentTarget.open && !data && load(group, 0)}>
  <summary>{t('Affected pages by indexability')}</summary>
  {#if data}
    <div class="row">
      {#each Object.entries(labels) as [bucket, label]}
        <button class="button" aria-pressed={group === bucket} disabled={!data.coverage[bucket]}
          aria-disabled={loading || undefined} onclick={() => load(bucket, 0)}>{label} · {data.coverage[bucket]}</button>
      {/each}
    </div>
    <ul class="report-page-results" tabindex="-1" bind:this={list} aria-label={labels[group]}>
      {#each data.rows as [url, bucket, recorded]}
        <li>
          {#if recorded}<a href={urlDetailHref(url, from, rule)} dir="ltr">{url}</a>
          {:else}<bdi dir="ltr">{url}</bdi>{/if}
          <span class="muted">{recorded ? labels[bucket] : t('Not in the URL inventory')}</span>
        </li>
      {/each}
    </ul>
    <div class="row report-pagination" bind:this={pagination}>
      {#if data.total > limit}
        <button class="button" disabled={!offset} onclick={() => load(group, offset-limit)}>{t('Previous pages')}</button>
        <button class="button" disabled={offset+limit >= data.total} onclick={() => load(group, offset+limit)}>{t('Next pages')}</button>
      {/if}
      {#if data.total}<a href={endpoint(group)+'&export=csv'} download>{t('Download CSV')} · {labels[group]}</a>{/if}
    </div>
  {/if}
  <p class="muted" role="status">
    {#if loading}{t('Loading page evidence…')}
    {:else if error}{error}
    {:else if data?.total}{labels[group]} · <bdi dir="ltr">{offset+1}–{offset+data.rows.length} / {data.total}</bdi>
    {:else}{t('No matching page results.')}{/if}
  </p>
  {#if error}<button class="button" onclick={() => retry()}>{t('Retry')}</button>{/if}
</details>
<style>
  .reach button[aria-pressed=true] { border-color: currentColor; font-weight: 700; }
  .reach a, .reach bdi { overflow-wrap: anywhere; }
</style>
