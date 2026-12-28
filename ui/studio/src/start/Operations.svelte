<script>
  import { RETENTION_MS } from '../../../workbench/live.js';
  import Icon from '../Icon.svelte';
  import { t } from '../../../workbench/locale.js';
  import { formatDate, reportHref } from '../../../workbench/core.js';

  let { run, latestId, schedules, scheduleError, loadSchedules } = $props();
  let focused = $state(false);
  const upcoming = $derived(schedules.filter(item => item.enabled && item.nextAt)
    .sort((a, b) => a.nextAt.localeCompare(b.nextAt))[0]);
  const running = $derived(run?.status === 'running');
  const complete = $derived(run?.status === 'complete');
  let expired = $state(false);
  $effect(() => {
    const remaining = complete && !run.auditId ? Date.parse(run.finishedAt) + RETENTION_MS - Date.now() : NaN;
    expired = remaining <= 0;
    if (remaining > 0) {
      const timer = setTimeout(() => expired = true, remaining);
      return () => clearTimeout(timer);
    }
  });
  const label = $derived(run?.source === 'validation' ? {
    running: t('Validating fixes'), complete: t('Validation complete'), cancelled: t('Validation cancelled'), error: t('Validation inconclusive'),
  }[run.status] : { running: run?.source === 'schedule' ? t('Scheduled crawl running') : t('Audit running'),
    complete: run?.auditId ? t('Report saved') : expired ? t('Temporary report expired') : t('Temporary report ready'),
    cancelled: t('Audit cancelled'), error: t('Audit failed') }[run?.status]);
  const progress = $derived(t(run?.activity) || (run?.pages?.completed
    ? t(run.pages.completed === 1 ? '{count} page checked' : '{count} pages checked', { count: run.pages.completed }) : t('Starting…')));
</script>

<aside class={['overview-operations', { 'has-live-run': running || (complete && !run.auditId) }]} aria-label={t('Operations')}>
  {#if run?.runId && (focused || !complete || !run.auditId || run.auditId !== latestId)}
    <section>
      <h2>{t('Workspace activity')}</h2>
      <div class="overview-operational" role="status">
        <span class={['pill', run.status === 'error' ? 'danger' : running ? 'info' : expired ? '' : 'ok']}>{label ?? t('Audit activity')}</span>
        <strong>{run.url ?? t('Audit')}</strong>
        {#if running}<p class="muted">{progress}</p>{/if}
        {#if run.status === 'error' && run.error?.message}<p class="muted">{run.error.message}</p>{/if}
        {#if !expired}
          <a class="inline-action" onfocus={() => focused = true} onblur={() => focused = false}
            href={!running && run.auditId ? reportHref(run.auditId) : '/activity?' + new URLSearchParams({ run: run.runId })}>
            {t(running ? 'View activity' : complete && run.auditId ? 'Open report' : 'View outcome')}<Icon name="arrow" size={16} />
          </a>
        {/if}
      </div>
    </section>
  {/if}
  {#if scheduleError || schedules.length}
    <section>
      <h2>{t('Next workspace crawl')}</h2>
      <div class="overview-operational">
        {#if scheduleError}
          <div class="overview-feedback"><p role="alert">{t('Could not load schedules.')}</p><button type="button" onclick={loadSchedules}>{t('Retry')}</button></div>
        {:else if upcoming}
          <strong>{upcoming.domain}</strong>
          <p class="muted">{upcoming.monitorMinutes ? upcoming.monitorMinutes + ' min' : t(upcoming.intervalHours === 24 ? 'Daily' : 'Weekly')} ·
            <time datetime={upcoming.nextAt}>{formatDate(upcoming.nextAt)}</time>
          </p>
        {:else}
          <p class="muted">{t('All schedules are paused.')}</p>
        {/if}
      </div>
      <a class="inline-action" href="/schedules">{t('Manage schedules')}<Icon name="arrow" size={16} /></a>
    </section>
  {/if}
</aside>
