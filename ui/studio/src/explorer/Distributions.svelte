<script>
  import { tick, onDestroy } from 'svelte';
  import { isolateLtr, t } from '../../../workbench/locale.js';
  import { download } from '../../../workbench/tools.js';
  import {
    budgetNames, canonicalAdvice, canonicalGroups, comparisonState, distributionCells, distributionColumns,
    distributionExport, distributionGroups, distributionSummary, groupMembers, imageCategories,
  } from '../../../workbench/distributions.js';
  import { quantity, share, measurementValue } from './coverage.js';
  import DataTable from '../start/DataTable.svelte';
  import InventoryLink from './InventoryLink.svelte';

  let { endpoint, selection } = $props();
  let panel;
  export function disclosure() { return panel; }
  let controller, loading, title = $state();
  let inputs = $state(budgetNames.map(() => undefined));
  let limits = [];
  let summary = $state.raw(null);
  let scan;
  let notice = $state('');
  let view = $state('');
  let filter = $state('');
  let group = $state.raw(null);
  let status = $state('');
  let offset = $state(0);
  let pair = $derived([['HTML lang', 'Alternate tags'], ['HTML region', 'Alternate regions']].find(names => names.includes(view)));
  let note = $derived(view.startsWith('Canonical') ? 'Another target may be intentional. Status uses recorded responses only.'
    : pair || view === 'Language coverage' ? 'Alternate groups may overlap. Up to 128 annotations per page. Incomplete pages have additional annotations.'
    : view.startsWith('Image alt') ? 'Pages can appear in more than one group.' : '');

  function reset() {
    loading?.abort();
    group = null;
    status = '';
  }

  function cancel() {
    controller?.abort();
    reset();
    summary = scan = null;
  }

  export function close() {
    cancel();
    panel.open = false;
  }

  onDestroy(cancel);

  async function load() {
    cancel();
    if (!panel.open) return;
    controller = new AbortController();
    const { signal } = controller;
    notice = t('Loading selected pages…');
    try {
      const result = await distributionSummary(endpoint, selection(), limits, signal, (count, total) => {
        if (!signal.aborted) notice = t('Processed {count} of {total} URLs…', { count, total });
      });
      if (signal.aborted) return;
      const total = result.summary.total;
      notice = total ? t('{total} matching URLs. Select a group for details and export.', { total }) : t('No matching pages');
      if (!total) return;
      ({ summary, scan } = result);
      filter = '';
      view = budgetNames[limits.findIndex(n => n != null)] ?? Object.keys(summary.classify)[0];
    } catch (error) {
      if (!signal.aborted) notice = error.message;
    }
  }

  async function select(label, count, metric, cursor = 0, start = 0) {
    reset();
    loading = new AbortController();
    const { signal } = loading;
    const rows = [];
    const size = Math.min(2000, count - start);
    status = t('Loading matching URLs…');
    try {
      for await (const row of scan(cursor, signal)) {
        if (signal.aborted) return;
        cursor++;
        if ([summary.classify[metric](row)].flat().includes(label)) rows.push(row);
        if (rows.length === size) break;
      }
      if (signal.aborted) return;
      if (rows.length !== size) throw new Error(t('Inventory changed. Reopen distributions.'));
      const advice = (metric === canonicalGroups || metric === groupMembers) && canonicalAdvice[rows[0]?.comparison?.canonical];
      group = { label, count, metric, cursor, start, rows, advice };
      status = '';
      offset = 0;
      await tick();
      if (!signal.aborted) title.focus();
    } catch (error) {
      if (!signal.aborted) status = error.message;
    }
  }

  function save() {
    const data = distributionExport(group.rows, group.metric, group.label, summary.limits);
    download('selection.json', JSON.stringify(data), 'application/json');
  }

  function canonicalEvidence(row) {
    return [t(row.canonicalEvidence?.state ?? 'Unmeasured'), ...(row.canonicalEvidence?.sources ?? []).map(s =>
      s.source + ' · ' + (s.destination || t('Invalid')) + (s.queryRedacted ? t(' (query hidden)') : '') + ' · ' +
      (s.status ? 'HTTP ' + s.status : t('Target unverified'))), row.canonicalEvidence?.truncated && t('First 8 declarations')].filter(Boolean).join(' / ');
  }
</script>

<details class="investigation-disclosure" bind:this={panel} ontoggle={load}>
  <summary>{t('Page distributions')}</summary>
  <details>
    <summary>{t('Page budgets · bytes')}</summary>
    <form class="row" onsubmit={event => { event.preventDefault(); limits = inputs.map(value => value ?? null); load(); }}>
      {#each budgetNames as name, i}
        <label class="field">{t(name)}<input type="number" min="0" max="1000000000" step="1" placeholder={t('Optional')} bind:value={inputs[i]}/></label>
      {/each}
      <button type="submit">{t('Apply budgets')}</button>
    </form>
  </details>
  <div class="stack">
    <p role="status">{notice}</p>
    {#if summary}
      <div class="row">
        <select aria-label={t('Distribution')} bind:value={view} onchange={() => { filter = ''; reset(); }}>
          {#each Object.keys(summary.classify) as metric}<option value={metric}>{t(metric)}</option>{/each}
        </select>
        <input placeholder={t('Filter groups')} aria-label={t('Filter groups')} bind:value={filter} oninput={reset}/>
      </div>
      <div class="stack">
        {#if view === 'Link score by shortest link distance' && summary.points.length}
          {const depth = $derived(Math.max(1, ...summary.points.map(r => r.linkDistance)))}
          <figure class="link-score-plot">
            <div><span>{t('Score 100')}</span><span>0</span></div>
            <svg role="img" aria-label={t('Link score from 0 to 100 by shortest link distance. Select a region using the table.')}>
              {#each summary.points as point}<circle cx={point.linkDistance * 100 / depth + '%'} cy={100 - point.linkScore + '%'} r="3"/>{/each}
            </svg>
            <figcaption>{t('Shortest link distance · 0 to {depth}', { depth })}</figcaption>
          </figure>
          <p>{t('Plot shows the first {count} measured URLs (up to 2,000). Counts include all matching URLs.', { count: quantity(summary.points.length) })}</p>
        {:else if view.startsWith('Image alt')}
          {const total = $derived(summary.images.reduce((n, value) => n + value, 0))}
          <DataTable label={t('Image occurrences')} headers={['Image alternatives', 'Occurrences', 'Share of measured images']}>
            {#each imageCategories as label, i}
              <tr><td>{t(label)}</td><td>{quantity(summary.images[i])}</td><td>{total ? share(summary.images[i], total) : '—'}</td></tr>
            {/each}
          </DataTable>
        {/if}
        {#if note}<p>{t(note)}</p>{/if}
        {#if budgetNames.includes(view)}
          <p>{t('Decoded response bodies in bytes, excluding headers. Total includes the final document, captured frame documents and observed subresource responses, including repeated requests and redirect bodies. Cache hits without requests add nothing. Partial totals are lower bounds. Limits in bytes · ')}{summary.limits[budgetNames.indexOf(view)] ?? t('none')}</p>
        {/if}
        <div class="distribution-tables">
          {#each pair ?? [view] as metric (metric)}
            {const data = $derived(distributionGroups(summary, metric, filter))}
            <div class="stack">
              <h3>{t(metric)}</h3>
              <p>{t('Showing {shown} of {total} groups.', { shown: quantity(data.rows.length), total: quantity(data.matched) })}</p>
              {#if data.dom}
                <p>{t('{count} comparable pages of {total}. HTML only. Multiple declarations overlap. Replaced links count once as modified. First three examples, queries hidden.', { count: quantity(data.population), total: quantity(summary.total) })}</p>
              {:else if data.byGroup}
                <p>{t('{count} exact groups in this selection. Canonical assessments use all recorded members. A shared target can be intentional.', { count: quantity(data.population) })}</p>
              {/if}
              <DataTable label={t(metric)} headers={['Group', 'URLs', data.byGroup ? 'Share of exact groups' : data.dom ? 'Share of comparable pages' : 'Share of matching URLs']}>
                {#each data.rows as row}
                  <tr>
                    <td><button type="button" onclick={() => select(row.key, row.urls, metric)}>{row.label}</button></td>
                    <td>{quantity(row.urls)}</td>
                    <td>
                      {#if row.excluded}{t('Excluded')}
                      {:else if data.population}
                        <div class="row">
                          {#if row.key !== 'Unmeasured'}<meter min="0" max={data.population} value={row.count} aria-label={row.label}></meter>{/if}
                          {#if data.byGroup}{quantity(row.count)} / {quantity(data.population)} · {/if}<bdi dir="ltr">{share(row.count, data.population)}</bdi>
                        </div>
                      {:else}—{/if}
                    </td>
                  </tr>
                {/each}
              </DataTable>
            </div>
          {/each}
        </div>
      </div>
      <div class="stack">
        {#if status}<p role="status">{status}</p>{/if}
        {#if group}
          {const { metric, rows, label, start, count, cursor } = $derived(group)}
          <h3 tabindex="-1" bind:this={title}>{t(label)} · {t('{range} of {total}', { range: isolateLtr(quantity(start + 1) + '–' + quantity(start + rows.length)), total: quantity(count) })}</h3>
          {#if group.advice}<p>{group.advice}</p>{/if}
          <DataTable {label} headers={distributionColumns(metric)}>
            {#each rows.slice(offset, offset + 50) as row}
              <tr>
                <td><InventoryLink url={row.url} reason={t(metric) + ' · ' + t(label)}
                  topic={metric.startsWith('Canonical') || metric === canonicalGroups ? 'index' :
                    ['Link score by shortest link distance', 'Distinct referring pages · all link types', 'Followed incoming occurrences'].includes(metric) ? 'links' : 'distribution'}/></td>
                {#if metric.startsWith('Content comparison') || metric.startsWith('Duplicate group')}
                  <td>{t(comparisonState(row))}{#if row.comparison?.similar} · <InventoryLink url={row.comparison.similar}/>{/if}</td>
                  <td>
                    {#if row.comparison?.group}
                      {const members = $derived(summary.groups.get(groupMembers).get(row.comparison.group))}
                      <button type="button" onclick={() => select(row.comparison.group, members, groupMembers)}>{row.comparison.group} · {members} / {row.comparison.members}</button>
                    {:else}—{/if}
                  </td>
                  <td>{t(row.comparison?.canonical ?? '—')}</td><td>{canonicalEvidence(row)}</td>
                {:else}
                  {#each distributionCells(row, metric, label, summary.limits) as cell}<td>{typeof cell === 'number' ? measurementValue(cell) : cell ?? '—'}</td>{/each}
                {/if}
              </tr>
            {/each}
          </DataTable>
          <div class="row">
            <button type="button" disabled={!offset} onclick={() => offset -= 50}>{t('Previous')}</button>
            <button type="button" disabled={offset + 50 >= rows.length} onclick={() => offset += 50}>{t('Next')}</button>
            <button type="button" onclick={save}>{t(count > 2000 ? 'Export loaded URLs' : 'Export selection')}</button>
            {#if start + rows.length < count}<button type="button" onclick={() => select(label, count, metric, cursor, start + rows.length)}>{t('Load next URLs')}</button>{/if}
            {#if start > 0}<button type="button" onclick={() => select(label, count, metric)}>{t('Back to first URLs')}</button>{/if}
          </div>
        {/if}
      </div>
    {/if}
  </div>
</details>
