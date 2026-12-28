<script>
  import ScoreChart from '../library/ScoreChart.svelte';
  import { api, chartPoints, conservativeScoreBounds, differentScoringModel, domainTrendPath,
    reportHref, scoringModelLabel } from '../../../workbench/core.js';
  import { pointChange } from '../../../workbench/library.js';
  import { t } from '../../../workbench/locale.js';
  import Score from './Score.svelte';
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
      let difference;
      if (previous && !modelChanged && chartPoints([previous, latest]).length === 2) {
        const comparison = await api('/api' + reportHref(latest.auditId) + '/compare?' + new URLSearchParams({ against: previous.auditId }))
          .catch(() => null);
        difference = comparison?.scoreDelta;
      }
      const records = recorded.filter(point => Number.isFinite(point.score) || conservativeScoreBounds(point)).reverse();
      return { latest, previous, points, records, modelChanged, difference };
    } finally { loading = false; }
  }
</script>

<div aria-busy={loading}>
  {#await pending}
    <p class="lib-state muted" role="status">{t('Loading score history…')}</p>
  {:then data}
    {#if !data}
      <p class="lib-state muted">{t('No completed audits with a recorded score.')}</p>
    {:else}
      {const latest = $derived(data.latest)}
      {#if data.previous || !overview}
        <div class="lib-trend-details">
          <div>
            <span class="lib-meta">{t('Latest audit')}</span>
            <Score audit={latest} value={latest.score} />
            <span class="lib-meta">{scoringModelLabel(latest.scoringVersion)}</span>
          </div>
          {#if Number.isFinite(data.difference)}
            <div><span class="lib-meta">{t('Difference from previous audit')}</span><strong>{pointChange(data.difference)}</strong></div>
          {/if}
          {#if data.modelChanged}<p class="muted">{t('Scoring model changed since the previous audit.')}</p>{/if}
          <a class="button lib-small-button" href={reportHref(latest.auditId) + (data.previous ? '#audit-comparison' : '')}>
            {t(data.previous ? 'Compare last two audits' : 'Open latest report')}
          </a>
        </div>
      {/if}
      {#if data.points.length}
        <ScoreChart points={data.points}/>
      {:else}<p class="lib-state muted">{t('No comparable scores available to plot.')}</p>{/if}
      {#if data.records.length}
        <details class="lib-history-detail">
          <summary>{t(data.records.length === 1 ? 'View {count} recorded score' : 'View {count} recorded scores', { count: data.records.length })}</summary>
          <Table title={t('Recorded scores')} headings={[['Date and time'], ['Score'], ['Scoring model'], ['Engine version']]}>
            {#each data.records as point (point.auditId)}
              <tr>
                <td><a class="lib-strong-link" href={reportHref(point.auditId)}><AuditStamp id={point.auditId} date={point.date} /></a></td>
                <td><Score audit={point} value={point.score} /></td>
                <td>{scoringModelLabel(point.scoringVersion)}</td><td>{point.engineVersion || '—'}</td>
              </tr>
            {/each}
          </Table>
        </details>
      {/if}
    {/if}
  {:catch error}
    <div class="lib-state lib-state-error">
      <p role="alert"><strong>{t('Could not load score history.')}</strong> {error.message}</p>
      <button type="button" class="button" onclick={() => { loading = true; pending = load(); }}>{t('Try again')}</button>
    </div>
  {/await}
</div>
