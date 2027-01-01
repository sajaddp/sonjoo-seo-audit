<script>
  import { onMount } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { api, formatDate, reportHref } from '../../../workbench/core.js';
  import { recorded, difference } from '../../../workbench/history-metrics.js';
  import { download } from '../../../workbench/tools.js';
  import DataTable from '../start/DataTable.svelte';

  let { context } = $props();
  const reference = $derived(recorded(context));
  let audits = $state.raw([]);
  let reports = $state.raw([]);
  let selected = $state([]);
  let category = $state('');
  let status = $state('');
  let loading = $state(false);
  let comparing = $state(false);
  let more = $state(true);
  let offset = 0;
  const rules = $derived(new Map(reports.flatMap(report => [...report.rules])));
  const categories = $derived([...new Set([...rules.values()].map(item => item.category))]);
  const limits = $derived(reports.map(report => difference(reference, report)));
  const columns = $derived(reports.map((report, index) => [
    report.domain, formatDate(report.date), report.scope, report.rendering, (report.pages ?? t('Unknown')) + ' pages',
    'v' + (report.version ?? '?'), limits[index] || t('Failed checks') + ' · ' + (report.failures ?? '—'),
  ].join(' · ')));
  const rows = $derived([...rules].filter(([, rule]) => !category || category === rule.category).map(([id, rule]) => ({
    name: rule.category + ' · ' + rule.name + ' (' + id + ')',
    cells: reports.map((report, index) => {
      const stat = report.rules.get(id);
      if (!stat) return { text: 'Not recorded' };
      const note = difference(reference, report, id);
      const text = (stat.affected == null ? 'Unmeasured' : stat.affected + ' / ' + stat.measured)
        + (note && note !== limits[index] ? ' · ' + note : '');
      return { href: reportHref(report.id) + '#finding-' + encodeURIComponent(id), text };
    }),
  })));

  async function load() {
    loading = true;
    try {
      const list = await api('/api/audits?status=completed&includeValidation=false&limit=50&offset=' + offset);
      audits = [...audits, ...list.filter(row => row.auditId !== reference.id)];
      offset += list.length;
      more = list.length === 50;
    } catch (error) { status = error.message; }
    finally { loading = false; }
  }

  async function compare() {
    if (!selected.length || selected.length > 4) {
      status = 'Select one to four additional audits.';
      return;
    }
    comparing = true;
    status = 'Reading saved reports…';
    reports = [];
    category = '';
    try {
      const next = [reference];
      for (const id of selected) next.push(recorded(await api('/api/audits/' + encodeURIComponent(id))));
      reports = next;
      status = 'Differences in coverage, settings or scoring versions limit comparability.';
    } catch (error) { status = error.message; }
    finally { comparing = false; }
  }

  function save() {
    download('comparison.json', JSON.stringify({
      columns, category, unit: 'affected / evaluated pages',
      rows: rows.map(row => [row.name, ...row.cells.map(cell => cell.text)]),
    }, null, 2));
  }
  onMount(() => { load(); });
</script>

<div class="stack investigation-disclosure-body">
  <p>{t('Reference ·')} {reference.domain}{t('. Select up to four additional audits. Affected / evaluated counts refer to pages.')}</p>
  <select multiple size="6" aria-label={t('Additional audits')} bind:value={selected} disabled={comparing}
    onchange={() => { status = ''; reports = []; }}>
    {#each audits as audit}
      <option value={audit.auditId}>{audit.domain} · {formatDate(audit.completedAt)} · {audit.auditId}</option>
    {/each}
  </select>
  {#if more}<button type="button" disabled={loading || comparing} onclick={load}>{t('Load older audits')}</button>{/if}
  <button type="button" disabled={comparing} onclick={compare}>{t('Compare selected sites')}</button>
  <p role="status">{status}</p>
  {#if reports.length}
    <div class="stack">
      <select aria-label={t('Comparison category')} bind:value={category}>
        <option value="">{t('All categories')}</option>
        {#each categories as item}<option value={item}>{item}</option>{/each}
      </select>
      <button type="button" onclick={save}>{t('Export comparison')}</button>
      <div class="cross-site-results">
        <DataTable label="Cross-site findings" headers={['Rule · affected / evaluated pages', ...columns]}>
          {#each rows as row}
            <tr>
              <td>{row.name}</td>
              {#each row.cells as cell}
                <td>{#if cell.href}<a href={cell.href}>{cell.text}</a>{:else}{cell.text}{/if}</td>
              {/each}
            </tr>
          {/each}
        </DataTable>
      </div>
    </div>
  {/if}
</div>
