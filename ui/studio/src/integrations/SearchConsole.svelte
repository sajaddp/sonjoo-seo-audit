<script>
  import { tick } from 'svelte';
  import { isolateLtr, language, translated, t } from '../../../workbench/locale.js';
  import { startAudit } from '../Confirm.svelte';
  import { safeAddress, urlDetailHref } from '../../../workbench/core.js';
  import DataTable from './DataTable.svelte';
  import Insights from './Insights.svelte';

  let { performance, inspection, error, context } = $props();
  const measured = value => value != null && value !== '' && Number.isFinite(Number(value));
  const count = value => measured(value) ? Number(value).toLocaleString(language) : '—';
  const percent = value => Number(value).toLocaleString(language, { style: 'percent', maximumFractionDigits: 2 });
  const matches = new Map([['matched', 'In both'], ['unmatched', 'Search Console only'], ['missing', 'No Google match'], ['invalid', 'Invalid URL'], ['duplicate', 'Duplicate'], ['ambiguous', 'Ambiguous']]);
  const labels = [t('Page'), t('Match'), t('Clicks'), t('Impressions'), 'CTR', t('Avg. position')];
  const rows = $derived(performance?.rows ?? []);
  const matched = $derived(rows.filter(row => row[0] === 'matched'));
  const total = column => matched.reduce((sum, row) => sum + Number(row[column]), 0);
  const clicks = $derived(total(6));
  const impressions = $derived(total(7));
  const saved = history.state?.searchConsole;
  let search = $state(saved?.query ?? '');
  let match = $state(saved?.match ?? '');
  let order = $state(saved?.order ?? '');
  let offset = $state(saved?.offset ?? 0);
  let list = $state(), searchInput = $state();
  let starting = $state.raw(null);
  let failed = $state.raw(null);
  const selected = $derived.by(() => {
    const term = search.trim().toLowerCase();
    const results = rows.filter(row => (!match || match === row[0]) && [row[1], row[5]].some(url => url.toLowerCase().includes(term)));
    const sort = Number(order);
    if (sort) {
      const direction = sort < 8 ? -1 : 1;
      results.sort((a, b) => measured(a[sort]) && measured(b[sort])
        ? direction * (Number(a[sort]) - Number(b[sort]))
        : Number(measured(b[sort])) - Number(measured(a[sort])));
    }
    return results;
  });
  const max = $derived(selected.reduce((peak, row) => Math.max(peak, Number(row[7]) || 0), 0));
  const first = $derived(offset < selected.length ? offset : 0);
  const end = $derived(Math.min(first + 50, selected.length));

  function remember() {
    if (location.hash === '#search-console' && list?.isConnected) {
      history.replaceState({ searchConsole: { query: search, match, order, offset: first } }, '');
    }
  }
  $effect(remember);

  async function navigate(start) {
    offset = start;
    await tick();
    list.querySelector('.table-scroll')?.focus();
  }

  async function audit(row, trigger) {
    if (starting) return;
    starting = row;
    failed = null;
    try {
      const result = await startAudit(JSON.stringify({ url: row[1] || row[5], crawl: false, save: !context.retained }));
      if (result) location.assign('/activity?' + new URLSearchParams({ run: result.runId, open: 'report' }));
      else tick().then(() => trigger.focus());
    } catch (error) {
      failed = { row, error };
    } finally { starting = null; }
  }

  const groups = $derived(Object.entries(performance?.queries?.byQuery ?? {}).filter(([, pages]) => Object.keys(pages).length > 1));
  const shared = $derived(new Set(groups.flatMap(([, pages]) => Object.keys(pages))));
  let overlap = $state(), body = $state();
  let filter = $state('');
  let page = $state('');
  let query = $state('');
  let groupStart = $state(0);
  let queryStart = $state(0);
  const entries = $derived.by(() => {
    const term = filter.trim().toLowerCase();
    return query
      ? Object.entries(performance.queries.byQuery[query]).sort((a, b) => b[1].impressions - a[1].impressions)
      : groups.filter(([name, pages]) => page ? Object.hasOwn(pages, page) :
        name.toLowerCase().includes(term) || Object.keys(pages).some(url => url.toLowerCase().includes(term)));
  });
  const start = $derived(query ? queryStart : groupStart);
  const stop = $derived(Math.min(start + 25, entries.length));

  async function show(name, index = 0) {
    query = name;
    if (query) queryStart = index;
    else groupStart = index;
    await tick();
    body.focus();
  }
  async function forPage(url) {
    page = url;
    filter = '';
    overlap.open = true;
    await show('');
    overlap.scrollIntoView({ block: 'center' });
  }
</script>

<svelte:window onhashchange={remember}/>

{#snippet sharedButton(url)}
  {#if shared.has(url)}
    <button class="button" type="button" aria-label={t('Shared queries') + ' · ' + url} onclick={() => forPage(url)}>{t('Shared queries')}</button>
  {/if}
{/snippet}

{#snippet values(clicks, impressions, ctr, position, bars)}
  <td><span class="google-stat-label" aria-hidden="true">{labels[2]}</span>{count(clicks)}</td>
  <td>
    <span class="google-stat-label" aria-hidden="true">{labels[3]}</span>
    {#if bars}
      <span class="google-volume">{count(impressions)}{#if max > 0 && measured(impressions)}<meter aria-hidden="true" {max} value={impressions}></meter>{/if}</span>
    {:else}{count(impressions)}{/if}
  </td>
  <td><span class="google-stat-label" aria-hidden="true">{labels[4]}</span>{measured(ctr) ? percent(ctr) : '—'}</td>
  <td><span class="google-stat-label" aria-hidden="true">{labels[5]}</span>{measured(position) ? Number(position).toFixed(2) : '—'}</td>
{/snippet}

<h2>Google Search Console</h2>
{#if error}<p role="alert">{error}</p>{/if}
{#if performance}
  <div class="stack google-results">
    <p class="muted">{performance.source}{performance.source.endsWith(' · Imported') ? ' ' + performance.date + ' UTC' : ''}</p>
    <h3>{t('Search performance for matched pages')}</h3>
    <dl class="google-metrics">
      {#each [[t('Matched pages'), count(matched.length)], [t('Clicks'), matched.length ? count(clicks) : '—'], [t('Impressions'), matched.length ? count(impressions) : '—'], ['CTR', impressions ? percent(clicks / impressions) : '—']] as [name, value]}
        <div><dt class="muted">{name}</dt><dd>{value}</dd></div>
      {/each}
    </dl>
    {#if performance.note}<p class="muted">{performance.note}</p>{/if}
    {#if context.retained && rows.length}<strong>{t('A new audit replaces this temporary report. Save it first to keep it.')}</strong>{/if}
    {#if performance.queries}
      <details class="google-overlap" bind:this={overlap}>
        <summary>{t('Possible keyword cannibalization')} ({count(groups.length)})</summary>
        <p class="muted">{t('Several pages can appear for the same query. Compare their titles and intent before making changes. Google may omit queries.')}</p>
        {#if performance.queries.truncated}<p>{t('Only the first 20,000 query and page pairs are included.')}</p>{/if}
        <input type="search" placeholder={t('Filter by query or URL')} aria-label={t('Filter by query or URL')} hidden={!!(page || query)} bind:value={filter} oninput={() => groupStart = 0}/>
        <div class="stack google-performance" tabindex="-1" bind:this={body}>
          {#if query}
            <div class="row"><button type="button" class="button" onclick={() => show('', groupStart)}>{t('Back')}</button><strong><bdi>{query}</bdi></strong></div>
            <DataTable label={t('Possible keyword cannibalization')} columns={[labels[0], t('Page title'), ...labels.slice(2)]}>
              {#each entries.slice(start, stop) as [url, row]}
                <tr>
                  <td><div class="google-page"><bdi>{url}</bdi>{@render sharedButton(url)}</div></td>
                  <td><bdi>{performance.queries.titles[url] || t('Title unavailable')}</bdi></td>
                  {@render values(row.clicks, row.impressions, row.ctr, row.position, false)}
                </tr>
              {/each}
            </DataTable>
          {:else}
            {#if page}<div class="row"><button type="button" class="button" onclick={() => forPage('')}>{t('All shared queries')}</button><bdi>{page}</bdi></div>{/if}
            {#each entries.slice(start, stop) as [name, pages]}
              <button type="button" class="google-query" onclick={() => show(name)}><bdi>{name}</bdi><span class="muted">{t('Pages')} · {count(Object.keys(pages).length)}</span></button>
            {:else}<p role="status">{t('No shared queries found in these results.')}</p>{/each}
          {/if}
          {#if entries.length > 25}
            <div class="row">
              <button type="button" class="button" disabled={!start} onclick={() => show(query, start - 25)}>{t('Previous')}</button>
              {start + 1}–{stop} / {entries.length}
              <button type="button" class="button" disabled={stop === entries.length} onclick={() => show(query, stop)}>{t('Next')}</button>
            </div>
          {/if}
        </div>
      </details>
      <Insights {performance} {context}/>
    {/if}
    {#if rows.length > 1}
      <div class="row google-filters">
        <input type="search" bind:this={searchInput} bind:value={search} oninput={() => offset = 0} placeholder={t('Filter by URL')} aria-label={t('Filter by URL')}/>
        <select aria-label={t('Filter by page match')} bind:value={match} onchange={() => offset = 0}>
          <option value="">{t('All pages')}</option>
          {#each matches as [key, name]}
            {const size = $derived(rows.filter(row => row[0] === key).length)}
            {#if size}<option value={key}>{t(name)} ({count(size)})</option>{/if}
          {/each}
        </select>
        <select aria-label={t('Sort pages by')} bind:value={order} onchange={() => offset = 0}>
          {#each [['', 'Report order'], ['7', 'Most impressions'], ['6', 'Most clicks'], ['8', 'Lowest CTR'], ['9', 'Best position']] as [key, name]}
            <option value={key}>{t(name)}</option>
          {/each}
        </select>
        <button type="button" class="button" hidden={!search && !match} onclick={() => { search = match = ''; offset = 0; searchInput.focus(); }}>{t('Clear filters')}</button>
      </div>
      <small class="muted">{t('Filters apply to the table. Bars compare impressions with the highest value in the selection.')}</small>
    {/if}
    <div class="stack google-performance" bind:this={list}>
      {#if selected.length}
        <DataTable columns={labels} label={t('Search performance by page')}>
          {#each selected.slice(first, end) as row}
            {const [status, url, httpStatus, , , raw] = $derived(row)}
            {const target = $derived(url || raw)}
            {const inventory = $derived(context.result.extras?.crawlIndex?.available)}
            {const href = $derived(url && (inventory ? urlDetailHref(url, 'search-console') : !context.result.run?.crawl && '#fix-queue'))}
            {const label = $derived(inventory && !httpStatus ? t('View details') : t('View issues'))}
            <tr>
              <td>
                {#if status === 'invalid' || !safeAddress(target)}{target}
                {:else}
                  <div class="google-page">
                    <bdi>{target}</bdi>
                    <div class="google-actions">
                      {#if href}<a {href} aria-label={t('{action} for {url}', { action: label, url: isolateLtr(target) })}>{label}</a>{/if}
                      {@render sharedButton(safeAddress(raw || url)?.split('#')[0])}
                      <button type="button" class="button" aria-label={t('Audit URL') + ' ' + isolateLtr(target)} disabled={starting === row} onclick={event => audit(row, event.currentTarget)}>{t(starting === row ? 'Starting…' : 'Audit URL')}</button>
                    </div>
                    <span role="alert" class="google-audit-error">
                      {#if failed?.row === row}{failed.error.message} {#if failed.error.status === 409}<a href="/activity">{t('View activity')}</a>{/if}{/if}
                    </span>
                  </div>
                {/if}
              </td>
              <td><span class="google-match">{translated ? t(matches.get(status) ?? status) : status}</span></td>
              {@render values(row[6], row[7], row[8], row[9], true)}
            </tr>
          {/each}
        </DataTable>
      {:else}<p role="status">{t('No matching pages. Check the URL or choose a different match filter.')}</p>{/if}
      {#if selected.length > 50}
        <div class="row">
          <button type="button" class="button" disabled={!first} onclick={() => navigate(first - 50)}>{t('Previous')}</button>
          {t('{range} of {total}', { range: isolateLtr(count(first + 1) + '–' + count(end)), total: count(selected.length) })}
          <button type="button" class="button" disabled={end === selected.length} onclick={() => navigate(end)}>{t('Next')}</button>
        </div>
      {/if}
    </div>
  </div>
{/if}
{#if inspection}
  <div class="stack google-results">
    <h3>{t('Latest URL inspection')}</h3><bdi>{inspection.rows[0][1]}</bdi><p class="muted">{inspection.source}</p>
    <DataTable label="Latest URL inspection" columns={['Field', t('Result')]}>
      {#each inspection.fields as name, i}<tr><td>{name}</td><td>{inspection.rows[0][6 + i] ?? '—'}</td></tr>{/each}
    </DataTable>
    <p class="muted">{inspection.note}</p>
  </div>
{/if}
