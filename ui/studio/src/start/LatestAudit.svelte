<script lang="ts">
  import Icon from '../Icon.svelte';
  import SharedDestination from "../SharedDestination.svelte";
  import { getAbortSignal } from 'svelte';
  import { affectedReach, api, issueAdvice, repairName, reportHref } from '../../../workbench/core.js';
  import { language, t } from '../../../workbench/locale.js';

  interface Audit {
    auditId: string;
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

  const checks = $derived([
    { label: t('Failed'), count: audit.failedCount, tone: 'danger' },
    { label: t('Warnings'), count: audit.warningCount, tone: 'warning' },
    { label: t('Passed'), count: audit.passedCount, tone: 'ok' },
  ]);
  const measured = $derived(checks.every(({ count }) => count != null && Number.isInteger(count) && count >= 0)
    && checks.some(({ count }) => count && count > 0));

</script>

{#if measured}
  <div class="health-strip">
    <div class="row justify-center">
      <strong>{t('Checks across pages')}</strong>
      <a class="inline-action" href={report + '#report-findings'}>{t('All checks')} <Icon name="arrow" size={17} /></a>
    </div>
    <dl class="grid grid-cols-3 gap-2">
      {#each checks as check}
        <div class={check.tone}>
          <dt>{check.label}</dt>
          <dd>{check.count?.toLocaleString(language ?? undefined)}</dd>
        </div>
      {/each}
    </dl>
  </div>
{/if}

<section class="overview-priorities">
  {#await priorities}
    <p class="muted" role="status">{t('Looking for fixes…')}</p>
  {:then fixes}
    {#if fixes.length}
      <header class="flex items-center justify-between gap-3">
        <h2>{t('Priority issues')}</h2>
        <a class="inline-action" href={report + '#fix-queue'}>{t('All issues')} <Icon name="arrow" size={17} /></a>
      </header>
      {#each fixes as fix, i}
        {const unverified = $derived(fix.reviewState === 'needs-verification')}
        <a class={['priority', {primary: i === 0}]} href={report + '#fix-' + encodeURIComponent(fix.ruleId)}>
          <span class={['badge', {warning: fix.status === 'warn' || unverified}]}>
            <span><Icon name={fix.ruleId.startsWith('links-') ? 'link' : 'issues'} size={17} /></span>
            {#if !unverified}<span class="sr-only">{t(fix.status === 'warn' ? 'Warning' : 'Failed')}</span>{/if}
          </span>
          <span>{t(repairName(fix))}{#if i === 0 && issueAdvice(fix, fix.recommendation)}
            <small class="muted">{t(issueAdvice(fix, fix.recommendation))}</small>
          {/if}</span>
          <small class="affected muted">{unverified ? t('Needs verification') : affectedReach(fix)}</small>
          <Icon class="muted" name="chevron" size={17} />
        </a>
        {#if i === 0}<SharedDestination {fix}/>{/if}
      {/each}
    {:else}
      <h2>{t('No prioritized fixes')}</h2>
      {#if !measured}<a href={report + '#report-findings'}>{t('Review all checks')}</a>{/if}
    {/if}
  {:catch}
    <p role="alert">{t('Could not load suggestions. ')}<a href={report + '#fix-queue'}>{t('Open Issues')}</a></p>
  {/await}
</section>

<style>
  .health-strip {
    text-align: center;
    padding: 1.25rem 1.5rem; border: 1px solid var(--line); border-radius: 20px;
  }
  small { display: block; font-size: .82rem; margin-block-start: 3px; }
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
    text-decoration: none; color: var(--ink);
    font-size: .94rem; gap: 12px; min-height: 62px; padding-block: 10px; border-block-end: 1px solid var(--line);
  }
  .priority:last-child { border: 0; }
  .priority:hover { background: var(--subtle); }
  .badge { display: grid; place-items: center; width: 36px; height: 36px; background: var(--danger-soft); color: var(--danger); border-radius: 11px; }
  .badge.warning { background: var(--warning-soft); color: var(--warning); }
  .affected { text-align: end; margin: 0; }
  @media (max-width: 720px) {
    .health-strip { padding: 15px; }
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
