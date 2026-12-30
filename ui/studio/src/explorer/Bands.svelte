<script>
  import { tick } from 'svelte';
  import { counted } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { measurementValue, quantity, share, thresholds } from './coverage.js';
  import { scanSummary } from '../../../workbench/distributions.js';
  import { download } from '../../../workbench/tools.js';
  import DataTable from '../start/DataTable.svelte';
  import InventoryLink from './InventoryLink.svelte';

  let { endpoint, selection, measures, label, switchable = false } = $props();
  let result = $state.raw(null), group = $state.raw(null), message = $state('');
  let active = $state(0);
  const paths = $derived(switchable && result?.series[1]);
  const unavailable = $derived(paths && !paths.measured && !paths.counts.has('No observed path'));
  let page = $state(0), title = $state(), drill;
  const pageSize = 50;

  $effect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    const series = measures.map(m => ({ ...m, counts: new Map(), measured: 0 }));
    const summary = {
      total: 0,
      add(row) {
        this.total++;
        for (const m of series) {
          const { band } = m.read(row);
          if (m.order.includes(band)) m.measured++;
          m.counts.set(band, (m.counts.get(band) ?? 0) + 1);
        }
      },
    };
    result = group = null;
    message = t('Loading selected pages…');
    scanSummary(endpoint, selection(), summary, signal, (count, total) => {
      message = t('Processed {count} of {total} URLs…', { count: quantity(count), total: quantity(total) });
    }).then(({ scan }) => {
      if (signal.aborted) return;
      result = { scan, total: summary.total, series };
      message = summary.total ? '' : t('No matching pages');
    }).catch(error => { if (!signal.aborted) message = error.message; });
    return () => { controller.abort(); drill?.abort(); };
  });

  function bandLabel(band) {
    if (band === '10+') return quantity(10) + '+';
    return /^\d+$/.test(band) ? quantity(Number(band)) : t(band);
  }

  function switchMeasure() {
    drill?.abort();
    group = null;
    message = '';
  }

  async function open(m, band, cursor = 0, start = 0) {
    drill?.abort();
    drill = new AbortController();
    const { signal } = drill;
    const count = m.counts.get(band);
    message = t('Loading matching URLs…');
    group = null;
    try {
      const rows = [];
      const size = Math.min(2000, count - start);
      for await (const row of result.scan(cursor, signal)) {
        signal.throwIfAborted();
        cursor++;
        const sample = m.read(row);
        if (sample.band === band) rows.push({ url: row.url, ...sample });
        if (rows.length === size) break;
      }
      if (rows.length !== size) throw new Error(t('Inventory changed. Reopen distributions.'));
      group = { m, band, rows, cursor, count, start };
      message = '';
      page = 0;
      await tick();
      title?.focus();
    } catch (error) { if (!signal.aborted) message = error.message; }
  }

  function save() {
    const { m, rows, start, count, band } = group;
    download('selected-urls.json', JSON.stringify({ source: label, filters: [...selection()], metric: m.label,
      band, total: result.total, count, start, rows }), 'application/json');
  }
</script>

<p role="status">{message}</p>
{#if result?.total}
  <strong>{#if !switchable}{label}{' · '}{/if}{t(result.total === 1 ? 'One URL matches the filters.' : 'Shares use all {count} filtered URLs.', { count: quantity(result.total) })}</strong>
  {#if switchable}
    <label class="field">{t('Measure')}
      <select bind:value={active} onchange={switchMeasure}>
        {#each result.series as m, i}
          <option value={i} disabled={i > 0 && unavailable && active !== i}>{t(m.label)}</option>
        {/each}
      </select>
    </label>
    {#if unavailable}<p class="muted">{t('No link distance evidence in this selection.')}</p>{/if}
  {:else if !result.series.some(m => m.measured)}
    <p>{t('No comparable page measurements for this selection.')}</p>
  {/if}
  <div class="band-charts">
    {#each switchable ? [result.series[active]] : result.series as m}
      <section>
        {#if !switchable}<h4>{t(m.label)}</h4>{/if}
        <p>{t('{count} of {total} measured', { count: quantity(m.measured), total: quantity(result.total) })}</p>
        {#if m.label === 'INP · ms' && !m.measured && (m.counts.has('Missing') || m.counts.has('Synthetic interaction'))}
          <small>{t('INP requires user interactions. Synthetic tests do not count as real interactions.')}</small>
        {:else if m.good != null && m.measured}
          <small>{thresholds(m.good, m.poor)}</small>
        {:else if !switchable && !m.measured}
          <small>{t('No comparable page measurements for this selection.')}</small>
        {/if}
        <DataTable label={t(m.label)} headers={['Range', 'URLs', 'Share of matching URLs']}>
          {#each [...m.counts].sort(([a],[b]) => (m.order.indexOf(a) + 1 || 100) - (m.order.indexOf(b) + 1 || 100)) as [band, n]}
            <tr>
              <td><button type="button" class="inline-action" aria-label={switchable ? undefined : t(band) + ' · ' + t(m.label)}
                aria-current={group?.m === m && group.band === band} onclick={() => open(m, band)}><bdi dir={band === '10+' ? 'ltr' : 'auto'}>{bandLabel(band)}</bdi></button></td>
              <td>{quantity(n)}</td>
              <td><bdi dir="ltr">{share(n, result.total)}</bdi>{#if m.order.includes(band)}<progress aria-hidden="true" max={result.total} value={n}></progress>{/if}</td>
            </tr>
          {/each}
        </DataTable>
      </section>
    {/each}
  </div>
{/if}
{#if group}
  <h4 bind:this={title} tabindex="-1">{t(group.m.label)} · <bdi dir={group.band === '10+' ? 'ltr' : 'auto'}>{bandLabel(group.band)}</bdi> · {counted(group.count, 'URL')}</h4>
  <div class="row">
    <button type="button" onclick={save}>{t('Export JSON')} · <bdi dir="ltr">{quantity(group.start + 1)}–{quantity(group.start + group.rows.length)}</bdi></button>
    {#if group.start + group.rows.length < group.count}
      <button type="button" onclick={() => open(group.m, group.band, group.cursor, group.start + group.rows.length)}>{t('Next batch')}</button>
    {/if}
    {#if group.start}<button type="button" onclick={() => open(group.m, group.band)}>{t('First batch')}</button>{/if}
  </div>
  <DataTable label={t('Matching URLs')} headers={['URL', group.m.label, 'Evidence']}>
    {#each group.rows.slice(page, page + pageSize) as item}
      <tr>
        <td><InventoryLink url={item.url} topic={switchable ? 'links' : 'performance'}
          reason={[!switchable && label, t(group.m.label), Number.isFinite(item.value) && measurementValue(item.value), (!switchable || !Number.isFinite(item.value)) && bandLabel(item.band)].filter(Boolean).join(' · ')}/></td>
        <td>{measurementValue(item.value)}</td>
        <td>{#if item.evidence}<details><summary>{t('Evidence')}</summary><pre>{JSON.stringify(item.evidence, null, 2)}</pre></details>{:else}{bandLabel(item.band)}{/if}</td>
      </tr>
    {/each}
  </DataTable>
  {#if group.rows.length > pageSize}
    <div class="row">
      <button type="button" disabled={!page} onclick={() => page -= pageSize}>{t('Previous')}</button>
      <bdi dir="ltr">{quantity(group.start + page + 1)}–{quantity(group.start + Math.min(group.rows.length, page + pageSize))}</bdi>
      <button type="button" disabled={page + pageSize >= group.rows.length} onclick={() => page += pageSize}>{t('Next')}</button>
    </div>
  {/if}
{/if}
<style>
  .band-charts { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 19rem), 1fr)); gap: 16px; }
  section { min-width: 0; }
  section:has(h4) { display: grid; grid-row: span 4; grid-template-rows: subgrid; row-gap: 0; align-items: start; }
  section:only-child { grid-column: 1 / -1; }
  .band-charts tr { position: relative; }
  .band-charts tr:hover { background: var(--subtle); }
  .band-charts tr:has(button:is(:focus-visible, [aria-current=true])) { background: var(--accent-soft); }
  .band-charts button.inline-action::after { content: ''; position: absolute; inset: 0; }
  .band-charts td:last-child { width: 40%; }
  label.field { width: min(100%, 24rem); }
  small { display: block; font-size: .82rem; color: var(--muted); }
  td { font-variant-numeric: tabular-nums; }
  button.inline-action { white-space: normal; text-align: start; padding-inline: 0; }
</style>
