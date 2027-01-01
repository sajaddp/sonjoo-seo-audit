<script>
  import { api, formatDate, reportHref } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { recorded, historyDifference } from '../../../workbench/history-metrics.js';
  import DataTable from '../start/DataTable.svelte';

  let { context, rule, host } = $props();

  async function load() {
    const current = recorded(context);
    const rows = await api('/api/audits?' + new URLSearchParams({ domain: current.domain, limit: 10, includeValidation: false }));
    const points = [];
    for (const row of rows.reverse()) {
      if (!host.open) return null;
      try {
        const report = row.auditId === current.id ? current : recorded(await api('/api/audits/' + encodeURIComponent(row.auditId)));
        const item = report.rules.get(rule);
        points.push({ report, value: rule ? item?.affected : report.failures, measured: rule ? item?.measured : report.pages });
      } catch {
        points.push({ report: { id: row.auditId, date: row.completedAt ?? row.startedAt, unavailable: true } });
      }
    }
    return points.map(({ report, value, measured }, index) => {
      const prev = points[index - 1];
      const incompatible = historyDifference(report, current, rule) || (prev && historyDifference(report, prev.report, rule));
      const delta = prev?.value != null && value != null && !incompatible ? +(value - prev.value).toFixed(2) : null;
      const change = incompatible || (delta == null ? '—' : (delta > 0 ? '+' : '') + delta);
      return { report, value, measured, change };
    });
  }
</script>

<div class="stack" role="status">
  {#await load()}
    {t('Loading recent saved audits…')}
  {:then points}
    {#if points}
      <small>{t('Latest 10 saved runs. Changes require matching settings, versions and measured populations. Select a date for evidence.')}</small>
      <DataTable label={t('History')} headers={['Audit', rule ? 'Affected pages' : 'Failed checks', 'Measured pages', 'Change']}>
        {#each points as { report, value, measured, change }}
          <tr>
            <td>
              {#if report.unavailable}{formatDate(report.date)}
              {:else}<a href={reportHref(report.id) + (rule ? '#finding-' + encodeURIComponent(rule) : '')}>{formatDate(report.date)}</a>{/if}
            </td>
            <td>
              {#if value == null}{report.unavailable ? t('Unavailable') : 'Unmeasured'}
              {:else}{value}{#if rule && measured > 0} <meter min="0" max={Math.max(measured, value)} {value} aria-label={String(value)}></meter>{/if}{/if}
            </td>
            <td>{measured ?? '—'}</td><td>{change}</td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  {:catch error}{error.message}{/await}
</div>

<style>
  td { min-inline-size: 7rem; }
  td:first-child, td:last-child { min-inline-size: 10rem; }
</style>
