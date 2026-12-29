<script>
  import { t } from '../../../workbench/locale.js';
  import { counts, groups } from '../../../workbench/logs.js';
  import DataTable from './DataTable.svelte';

  let { data, view, paths, overview, explore, observe } = $props();
  const headers = {
    frequency: ['Distinct URLs', 'HTTP outcomes', 'Current range check', 'Address source'],
    responses: ['HTTP outcomes', 'Permanent', 'Temporary', '4xx', '5xx'],
    budget: ['Paths', 'Repeat visits', 'With query', 'Query variants', 'Redirects', 'Errors'],
    cost: ['Mean bytes', '≥ 1 MiB', 'Mean duration (µs)', '≥ 1 second', 'Source fields'],
  };
  const variant = $derived(data.group === 'variant');
  const individual = $derived(data.group === 'event');
  const peak = $derived(Math.max(1, ...data.rows.map(row => row.events)));
  const columns = $derived([groups[data.group], 'Events', ...(variant ? ['Last crawl'] : []), ...headers[view],
    'First / last (' + data.zone + ')', ...(individual ? [] : ['Total bytes'])]);

  function choose(input, path) {
    if (!input.checked) paths.delete(path);
    else if (paths.size < 6) paths.add(path);
    else {
      input.checked = false;
      window.alert('Select up to six paths.');
    }
  }
</script>

{#snippet metric(m)}
  <td>
    {#if m.samples}
      {m.average.toLocaleString()}<br/><small>{m.min.toLocaleString()} – {m.max.toLocaleString()} · {m.samples} {t('samples')}</small>
    {:else}{t('Unavailable')}{/if}
  </td>
  <td>{m.samples ? m.atOrAbove : '—'}</td>
{/snippet}

{#if data.rows.length}
  <DataTable label="Crawler activity results" tableClass="log-activity" {columns}>
    {#each data.rows as row}
      <tr>
        <td>
          {#if individual}
            <strong>{t('File')} {row.source} {t('· line')} {row.line} · {row.bot}</strong>
            <div><bdi>{row.url}</bdi></div>
            {#if row.detail}<bdi>{row.detail}</bdi>{/if}
            <div>{row.first}{#if row.offset} {t('· Source offset')} {row.offset}{/if}</div>
            {#if row.device}<div>{t('Device ·')} {row.device}</div>{/if}
            <div>{t('Variant ·')} {row.variant ?? 'Unknown'}</div>
            {#if row.upstreamStatus}<div>{t('Upstream HTTP')} {row.upstreamStatus}</div>{/if}
            {#if row.destination}<div>{t('Location ·')} {row.destinationDetail ?? row.destination}</div>{/if}
            <button type="button" onclick={() => observe(row)}>{t('Use URL')}</button>
          {:else}
            {#if ['bot', 'ip'].includes(data.group)}
              <button type="button" onclick={event => explore(event.currentTarget, undefined, undefined, row)}>{row.key}</button>
            {:else}
              <bdi class="log-key">{row.key}</bdi>
            {/if}
            {#if row.detail}<div><bdi>{row.detail}</bdi></div>{/if}
            {#if row.inconsistent}<strong class="pill warning">{t('Mixed HTTP statuses')}</strong>{/if}
            <div class="row">
              <button type="button" onclick={event => explore(event.currentTarget, row.key)}>{t('Requests')}</button>
              {#if !overview && (variant || data.group === 'url')}
                {const path = $derived(row.key.split(':')[0])}
                <label><input type="checkbox" checked={paths.has(path)} data-path={path} onchange={event => choose(event.currentTarget, path)}/> {t('Compare path')}</label>
              {/if}
            </div>
          {/if}
        </td>
        <td class="log-volume">
          {row.events.toLocaleString()}
          {#if peak > 1}<meter min="0" max={peak} value={row.events} aria-hidden="true"></meter>{/if}
        </td>
        {#if variant}
          <td>
            {t('Latest HTTP')} {row.latestStatus ?? 'unknown'}
            {#if row.localLatestStatusAt}<div>{row.localLatestStatusAt.replace('T', ' ')}</div>{/if}
            <small>{row.daysSinceLastCrawl} {t('days before')} {row.referenceDate}</small>
          </td>
        {/if}
        {#if view === 'frequency'}
          <td>{row.distinctUrls ?? 'Unknown'}</td><td>{counts(row.outcomes)}</td>
          <td>{counts(row.identities)}</td><td>{counts(row.addressSources)}</td>
        {:else if view === 'responses'}
          <td>{counts(row.outcomes)}</td><td>{row.permanentRedirects}</td><td>{row.temporaryRedirects}</td>
          <td>{row.clientErrors}</td><td>{row.serverErrors}</td>
        {:else if view === 'budget'}
          <td>{row.distinctPaths}</td><td>{row.repeatedRequests}</td><td>{row.parameterRequests}</td><td>{row.parameterVariants}</td>
          <td>{row.permanentRedirects + row.temporaryRedirects}</td><td>{row.clientErrors + row.serverErrors}</td>
        {:else}
          {@render metric(row.bytes)}
          {@render metric(row.durationUs)}
          <td>{row.timeField || row.byteField ? [row.byteField, row.timeField].filter(Boolean).join(' · ') :
            ['source', 'event'].includes(data.group) ? 'Unavailable' : 'See requests'}</td>
        {/if}
        <td class="log-times">{row.localFirst?.replace('T', ' ')}<br/>{row.localLast?.replace('T', ' ')}</td>
        {#if !individual}
          <td>{#if row.totalBytes == null}{t('Unavailable')}{:else}{row.totalBytes.toLocaleString()}<br/><small>{row.bytes.samples} {t('samples')}</small>{/if}</td>
        {/if}
      </tr>
    {/each}
  </DataTable>
{:else}
  <p>{t('No matching requests. Try another date range or clear filters.')}</p>
{/if}
