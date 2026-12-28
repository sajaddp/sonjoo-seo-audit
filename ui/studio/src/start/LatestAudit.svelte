<script lang="ts">
  import { getAbortSignal } from 'svelte';
  import { affectedReach, api, conservativeScoreBounds, historyScoreNote, icon, issueAdvice,
    provisionalScore, repairName, reportHref, scoreHeadlineWithheld, sharedDestination } from '../../../workbench/core.js';
  import { language, t } from '../../../workbench/locale.js';
  import ScoreRing from './ScoreRing.svelte';

  interface Audit {
    auditId: string;
    overallScore?: number;
    failedCount?: number;
    warningCount?: number;
    passedCount?: number;
  }

  interface Fix {
    status: string;
    reviewState?: string;
    ruleId: string;
    recommendation: string;
  }

  // This component represents one immutable saved audit, including its initial fixes.
  let { audit }: { audit: Audit } = $props();
  const report = $derived(reportHref(audit.auditId));
  const priorities: Promise<Fix[]> = $derived(api('/api' + report + '?view=priorities', { signal: getAbortSignal() }));

  const bounds = $derived(conservativeScoreBounds(audit));
  const note = $derived(historyScoreNote(audit));
  const minimum = $derived(bounds && !bounds.uninformative && !scoreHeadlineWithheld(audit) && provisionalScore(audit));
  const score = $derived(minimum && bounds ? bounds.lower : !note && Number.isFinite(audit.overallScore) ? audit.overallScore : null);
  const checks = $derived([
    { label: t('Failed'), count: audit.failedCount, tone: 'danger' },
    { label: t('Warnings'), count: audit.warningCount, tone: 'warning' },
    { label: t('Passed'), count: audit.passedCount, tone: 'ok' },
  ]);
  const measured = $derived(checks.every(({ count }) => count != null && Number.isInteger(count) && count >= 0)
    && checks.some(({ count }) => count && count > 0));

  function symbol(name: string) {
    return (node: HTMLElement) => node.replaceChildren(icon(name, 17));
  }
</script>

<div class="health-strip">
  <a class="latest-score flex items-center gap-3" href={report}>
    {#if score != null}<ScoreRing {score} minimum={!!minimum} />{/if}
    <span>
      <strong>{t('Audit score')}</strong>
      <small class="muted">{minimum ? t('minimum') : score == null ? note ?? t('No score') : t('Out of 100')}</small>
    </span>
  </a>
  {#if measured}
    <div class="outcomes min-w-0 flex-1">
      <a class="inline-action" href={report + '#report-findings'}>
        {t('Scored checks across pages')} <span {@attach symbol('arrow')}></span>
      </a>
      <dl class="grid grid-cols-3 gap-2">
        {#each checks as check}
          <div class={check.tone}>
            <dt>{check.label}</dt>
            <dd>{check.count?.toLocaleString(language ?? undefined)}</dd>
          </div>
        {/each}
      </dl>
    </div>
  {:else}
    <a class="inline-action" href={report + '#report-findings'}>{t('All checks')} <span {@attach symbol('arrow')}></span></a>
  {/if}
</div>

<section class="overview-priorities">
  {#await priorities}
    <p class="muted" role="status">{t('Looking for fixes…')}</p>
  {:then fixes}
    {#if fixes.length}
      <header class="flex items-center justify-between gap-3">
        <h2>{t('Priority issues')}</h2>
        <a class="inline-action" href={report + '#fix-queue'}>{t('All issues')} <span {@attach symbol('arrow')}></span></a>
      </header>
      {#each fixes as fix, i}
        {const unverified = $derived(fix.reviewState === 'needs-verification')}
        <a class={['priority', {primary: i === 0}]} href={report + '#fix-' + encodeURIComponent(fix.ruleId)}>
          <span class={['badge', {warning: fix.status === 'warn' || unverified}]}>
            <span {@attach symbol(fix.ruleId.startsWith('links-') ? 'link' : 'issues')}></span>
            {#if !unverified}<span class="sr-only">{t(fix.status === 'warn' ? 'Warning' : 'Failed')}</span>{/if}
          </span>
          <span>{t(repairName(fix))}{#if i === 0 && issueAdvice(fix, fix.recommendation)}
            <small class="muted">{t(issueAdvice(fix, fix.recommendation))}</small>
          {/if}</span>
          <small class="affected muted">{unverified ? t('Needs verification') : affectedReach(fix)}</small>
          <span class="muted" {@attach symbol('chevron')}></span>
        </a>
        {#if i === 0}<div {@attach node => node.replaceChildren(sharedDestination(fix) ?? '')}></div>{/if}
      {/each}
    {:else}
      <h2>{t('No prioritized fixes')}</h2>
      <a href={report + '#report-findings'}>{t('Review all checks')}</a>
    {/if}
  {:catch}
    <p role="alert">{t('Could not load suggestions. ')}<a href={report + '#fix-queue'}>{t('Open Issues')}</a></p>
  {/await}
</section>

<style>
  .health-strip {
    display: flex; align-items: center; justify-content: space-between; gap: 1.75rem;
    padding: 1.25rem 1.5rem; border: 1px solid var(--line); border-radius: 20px;
  }
  .latest-score, .priority { text-decoration: none; color: var(--ink); font-size: 1rem; }
  .latest-score strong { font-weight: 650; }
  small { display: block; font-size: .82rem; margin-block-start: 3px; }
  .outcomes { text-align: center; }
  dl { margin: 8px 0 0; }
  dt { font-size: .875rem; }
  dd { font-size: 1.45rem; line-height: 1.3; font-weight: 700; margin: 2px 0 0; }
  .ok { color: var(--ok); }
  .danger { color: var(--danger); }
  .warning { color: var(--warning); }
  .overview-priorities { margin-block-start: 2rem; }
  header { margin-block-end: 10px; }
  .priority {
    display: grid; align-items: center; grid-template-columns: auto minmax(0, 1fr) minmax(auto, 32%) auto;
    font-size: .94rem; gap: 12px; min-height: 62px; padding: 10px 4px; border-block-end: 1px solid var(--line);
  }
  .priority:last-child { border: 0; }
  .priority:hover { background: var(--subtle); }
  .latest-score:hover strong { text-decoration: underline; }
  .badge { display: grid; place-items: center; width: 36px; height: 36px; background: var(--danger-soft); color: var(--danger); border-radius: 11px; }
  .badge.warning { background: var(--warning-soft); color: var(--warning); }
  .affected { text-align: end; margin: 0; }
  @media (max-width: 720px) {
    .health-strip { display: grid; grid-template-columns: minmax(0, 1fr); gap: 14px; padding: 15px; }
    .outcomes { border-block-start: 1px solid var(--line); padding-block-start: 12px; }
    .priority { grid-template-columns: auto minmax(0, 1fr) auto; gap: 4px 10px; }
    .affected { grid-area: 2 / 2; text-align: start; }
    .badge, .priority > :last-child { grid-row: span 2; }
  }
  @media (max-width: 390px) {
    dl { grid-template-columns: 1fr; }
    dl div { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
    dd { font-size: 1.1rem; margin: 0; }
  }
</style>
