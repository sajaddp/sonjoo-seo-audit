<script>
  import { language, t } from '../../../workbench/locale.js';
  import { counted } from '../../../workbench/core.js';
  import SummaryFacts from './SummaryFacts.svelte';

  let { coverage, score, caps, waived, reasons } = $props();
  const entries = $derived(coverage ? [
    [t('Scored'), coverage.measuredResults, 'measured'],
    [t('Advisory'), coverage.advisoryResults, 'advisory'],
    [t('Diagnostic'), coverage.diagnosticResults, 'advisory'],
    [t('Not measured'), coverage.notMeasuredResults, 'unmeasured'],
    [t('Not applicable'), coverage.notApplicableResults, 'unmeasured'],
    [t('Unknown applicability'), coverage.unknownApplicabilityResults, 'unmeasured'],
  ].filter(([, count]) => Number.isFinite(count)) : []);
  const total = $derived(entries.reduce((sum, [, count]) => sum + count, 0));
  const missing = $derived(Object.entries(coverage?.unmeasuredReasons ?? {}));
</script>

{#if coverage}
  <section class="report-summary-block">
    <h3>{t('Rule coverage')}</h3>
    <p class="muted">{counted(total, 'page result')}</p>
    <dl class="report-coverage-legend">
      {#each entries as [label, value, tone]}
        <div>
          <dt>{label}</dt>
          <dd>
            <span class="bucket-track" aria-hidden="true">
              <span data-tone={tone} style:width={(total ? 100 * value / total : 0) + '%'}></span>
            </span>
            <strong>{value.toLocaleString(language)}</strong>
          </dd>
        </div>
      {/each}
    </dl>
    <details class="report-disclosure">
      <summary>{t('Coverage details')}</summary>
      <div>
        <p class="muted">{t('Totals count individual rule results from each checked page.')}</p>
        <SummaryFacts items={[[t('Rules in catalog'), coverage.catalogSize], [t('Rules selected'), coverage.selectedRules]]}/>
        {#if coverage.inferred}<p class="muted">{t('Rule selection is inferred from saved results.')}</p>{/if}
        {#if missing.length}
          <ul class="report-line-list">
            {#each missing as [id, count]}
              <li><span>{reasons[id] ?? id.replaceAll('-', ' ')}</span><strong>{count.toLocaleString(language)}</strong></li>
            {/each}
          </ul>
        {/if}
      </div>
    </details>
  </section>
{/if}
{#if score}
  <section class="report-summary-block">
    <h3>{t('Score coverage')}</h3>
    {#if score.qualifier}<p class="muted">{score.qualifier}</p>{/if}
    {#if score.limited}<p class="muted">{t('Coverage is limited to the recorded crawl.')}</p>{/if}
    <SummaryFacts items={score.facts}/>
    {#if score.categories.length}
      <details class="report-disclosure">
        <summary>{t('Coverage by category')}</summary>
        <SummaryFacts items={score.categories}/>
      </details>
    {/if}
  </section>
{/if}
{#if caps.length || waived.length}
  <section class="report-summary-block report-score-note">
    <h3>{t('Foundational score limits')}</h3>
    {#if caps.length}
      <ul>
        {#each caps as entry}
          <li><strong>{Number.isFinite(entry.ceiling) ? 'Ceiling of ' + entry.ceiling + '/100' : t('Eligibility blocker')}</strong>{entry.reason ? ' · ' + entry.reason : ''}</li>
        {/each}
      </ul>
    {/if}
    {#if waived.length}
      <details class="report-disclosure">
        <summary>{t('Waived penalties')}</summary>
        <ul>{#each waived as label}<li>{label}</li>{/each}</ul>
      </details>
    {/if}
  </section>
{/if}
