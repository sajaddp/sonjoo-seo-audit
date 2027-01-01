<script>
  import { t } from '../../../workbench/locale.js';
  import { formatDate, categoryStatus, reportHref, scoringModelLabel } from '../../../workbench/core.js';
  import { ruleOutcomes, items } from './comparison.js';
  import { quantity } from './coverage.js';
  import DataTable from '../start/DataTable.svelte';
  import MeasurementDifferences from './MeasurementDifferences.svelte';
  import EvidenceDisclosure from './EvidenceDisclosure.svelte';
  import RuleChanges from './RuleChanges.svelte';
  import ChangeGroups from './ChangeGroups.svelte';
  import ComparisonTable from './ComparisonTable.svelte';

  let { data, context } = $props();
  const { previous, current, comparisonCoverage: coverage } = $derived(data);
  const comparable = $derived(coverage.comparable);
  const settings = $derived(items(data.measurementDifferences));
  const evidence = $derived({
    changed: [...items(data.evidenceChanges?.regressed), ...items(data.evidenceChanges?.improved)],
    added: items(data.evidenceChanges?.added),
    removed: items(data.evidenceChanges?.removed),
  });
  const notice = $derived.by(() => {
    if (data.scoringModelChanged) return 'Scoring models differ. Each audit shows its recorded results.';
    if (coverage.scopeDiffers) return 'Audit scope differs. Use matching scope and settings to verify changes.';
    if (!coverage.settingsRecorded) return 'At least one audit has no recorded settings. Rerun both with matching settings.';
    if (settings.some(({ material }) => material)) return 'Measurement settings differ. Use matching settings to verify changes.';
    return '';
  });
  const changes = {
    new: 'New', persistent: 'Persistent', resolved: 'Resolved',
    unverified: 'Not re-evaluated', unconfirmed: 'No comparable baseline',
  };
</script>

<div class="investigation-stack">
  {#if !comparable || notice}
    <p class="investigation-notice">{#if !comparable}<strong>{t('Not comparable')}</strong>{' '}{/if}{t(notice)}</p>
  {/if}
  {#if data.engineChanged}
    <p class="investigation-notice">{t('Audit engine changed from {before} to {after}.', { before: previous.engineVersion, after: current.engineVersion })}</p>
  {/if}
  <dl class="investigation-audit-strip">
    {#each [['Baseline audit', previous], ['Current audit', current]] as [label, report]}
      <div>
        <dt>{t(label)}</dt>
        <dd>
          <a class="investigation-address" href={reportHref(report.auditId)}>{report.startUrl ?? report.domain}</a>
          <span class="investigation-audit-metadata">
            {formatDate(report.startedAt)} · <bdi dir="ltr">{report.auditId}</bdi>
            {#if report.pagesAudited != null} · {t('{count} checked', { count: quantity(report.pagesAudited) })}{/if}
            · {scoringModelLabel(report.scoringVersion ?? report.run?.scoringVersion)}
          </span>
        </dd>
      </div>
    {/each}
  </dl>
  {#if data.ruleChanges?.length}
    <EvidenceDisclosure label={t('Affected URLs by rule')} size={data.ruleChanges.length} detail={false}>
      <RuleChanges {data} label={t('Affected URLs by rule')}/>
    </EvidenceDisclosure>
  {/if}
  <EvidenceDisclosure label={t('Findings by URL')} detail={false}>
    <ComparisonTable {changes} label={t('Findings by URL')} endpoint={context.base + '/compare'}
      query={{ against: previous.auditId, view: 'findings' }}
      help="Only a recorded pass for the same rule, URL and scoring model confirms a resolution. Site-wide checks stay in the rule summary."
      controls={[['change', 'Finding change', { '': 'All changes', ...changes }]]}
      headers={['Page and rule', 'Change', 'Previous', 'Current']}>
      {#snippet children(row)}
        <td>
          <div class="investigation-rule">
            <strong>{row.current?.ruleName ?? row.previous?.ruleName ?? row.ruleId}</strong>
            <bdi>{row.url}</bdi>
          </div>
        </td>
        <td>{t(changes[row.change])}</td>
        {#each [['previous', previous], ['current', current]] as [side, audit]}
          {const entry = $derived(row[side])}
          <td>
            {#if entry}
              {const outcome = $derived(ruleOutcomes[entry.status]?.[0] ?? entry.status)}
              <div class="investigation-rule">
                <a href={reportHref(audit.auditId) + '#finding-' + encodeURIComponent(row.ruleId)}
                  aria-label={outcome + ' · ' + t('{side} evidence for {rule} on {url}', { side: t(side === 'previous' ? 'Previous' : 'Current'), rule: row.ruleId, url: row.url })}>
                  {outcome}
                </a>
                <bdi>{entry.message}</bdi>
              </div>
            {:else}{t('No unique observation')}{/if}
          </td>
        {/each}
      {/snippet}
    </ComparisonTable>
  </EvidenceDisclosure>
  <div class="comparison-breakdown">
    <div class="investigation-findings">
      <h3>{t(comparable ? 'Rule changes' : 'Rule result differences')}</h3>
      <ChangeGroups rows={data.rules} {previous} {current} groups={[
        ['regressed', comparable ? 'Regressed rules' : 'Worse recorded outcomes'],
        ['improved', comparable ? 'Improved rules' : 'Better recorded outcomes'],
        ['added', 'Newly measured'], ['removed', 'No longer measured'],
      ]}/>
      {#if Object.values(evidence).some(rows => rows.length)}
        <div class="investigation-findings">
          <h3>{t('Advisory evidence changes')}</h3>
          <ChangeGroups rows={evidence} {previous} {current} groups={[
            ['changed', 'Changed observations'], ['added', 'New observations'], ['removed', 'Observations no longer available'],
          ]}/>
        </div>
      {/if}
    </div>
    <div class="investigation-findings category-coverage">
      <MeasurementDifferences {settings}/>
      <h3>{t('Coverage by category')}</h3>
      <DataTable headers={['Category', 'Previous', 'Current']} label={t('Coverage by category')}>
        {#each items(data.categoryDeltas) as row}
          <tr>
            <td>{row.categoryName}</td>
            <td>{categoryStatus(row.previousState)}</td>
            <td>{categoryStatus(row.currentState)}</td>
          </tr>
        {/each}
      </DataTable>
    </div>
  </div>
</div>
