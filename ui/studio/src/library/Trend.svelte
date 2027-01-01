<script>
  import FailureChart from '../library/FailureChart.svelte';
  import { api, chartPoints, differentScoringModel, domainTrendPath,
    reportHref, scoringModelLabel } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import AuditStamp from './AuditStamp.svelte';
  import Table from './Table.svelte';

  let { domain, overview = false } = $props();
  let pending = $state.raw(load());
  let loading = $state(true);

  async function load() {
    try {
      const recorded = await api(domainTrendPath(domain, 100));
      if (!recorded.length) return;
      const latest = recorded.at(-1);
      const previous = recorded.at(-2);
      const points = chartPoints(recorded);
      const modelChanged = previous && differentScoringModel(previous, latest);
      return { latest, previous, points, records:recorded.reverse(), modelChanged };
    } finally { loading = false; }
  }
</script>

<div aria-busy={loading}>
  {#await pending}
    <p class="lib-state muted" role="status">{t('Loading recent saved audits…')}</p>
  {:then data}
    {#if !data}
      <p class="lib-state muted">{t('No saved audits yet')}</p>
    {:else}
      {const latest = $derived(data.latest)}
      {#if data.previous || !overview}
        <div class="lib-trend-details">
          <div><span class="lib-meta">{t('Failed checks')}</span><strong>{latest.failedCount ?? '—'}</strong></div>
          <div><span class="lib-meta">{t('Pages checked')}</span><strong>{latest.pagesAudited ?? '—'}</strong></div>
          {#if data.modelChanged}<p class="muted">{t('Scoring model changed since the previous audit.')}</p>{/if}
          <a class="button lib-small-button" href={reportHref(latest.auditId) + (data.previous ? '#audit-comparison' : '')}>
            {t(data.previous ? 'Compare last two audits' : 'Open latest report')}
          </a>
        </div>
      {/if}
      {#if data.points.length}
        <FailureChart points={data.points}/>
      {:else}<p class="lib-state muted">{t('No comparable checks to plot.')}</p>{/if}
      {#if data.records.length}
        <details class="lib-history-detail">
          <summary>{t('Audit history')} ({data.records.length})</summary>
          <Table title={t('Audit history')} headings={[['Date and time'], ['Failed checks'], ['Pages checked'], ['Scoring model'], ['Engine version']]}>
            {#each data.records as point (point.auditId)}
              <tr>
                <td><a class="lib-strong-link" href={reportHref(point.auditId)}><AuditStamp id={point.auditId} date={point.date} /></a></td>
                <td>{point.failedCount ?? '—'}</td><td>{point.pagesAudited ?? '—'}</td>
                <td>{scoringModelLabel(point.scoringVersion)}</td><td>{point.engineVersion || '—'}</td>
              </tr>
            {/each}
          </Table>
        </details>
      {/if}
    {/if}
  {:catch error}
    <div class="lib-state lib-state-error">
      <p role="alert"><strong>{t('History unavailable')}</strong> {error.message}</p>
      <button type="button" class="button" onclick={() => { loading = true; pending = load(); }}>{t('Try again')}</button>
    </div>
  {/await}
</div>
