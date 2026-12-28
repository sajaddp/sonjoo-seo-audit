<script>
  import { t } from '../../../workbench/locale.js';
  import { counted, formatDate, reportHref } from '../../../workbench/core.js';
  import { binding, cadence, magnitude, pathFor } from '../../../workbench/library.js';
  import Table from './Table.svelte';
  import Icon from '../Icon.svelte';
  import MonitorTiming from './MonitorTiming.svelte';
  import ScheduleProfile from './ScheduleProfile.svelte';

  let { schedule, runState, changing, mutate } = $props();
  const { id, domain, enabled, intervalHours, nextAt, runs = [], monitorMinutes: monitor } = $derived(schedule);
  const frequency = $derived(monitor ? monitor + ' min' : intervalHours === 24 ? 'daily' : 'weekly');
  const following = $derived(frequency === 'daily' ? 'weekly' : 'daily');
  const observation = $derived(runs.find(run => run.monitorResult)?.monitorResult);
  const tracked = $derived(runState?.url === schedule.url && runState);
  const scheduleState = $derived(cadence(schedule));
  const savedMode = $derived(schedule.profileMode ?? 'frozen');
  const original = $derived(savedMode === 'named' ? String(schedule.profileId) : savedMode);
  const profileText = $derived(savedMode === 'frozen' ? 'Saved audit settings' : savedMode === 'named'
    ? schedule.profileAvailable === false ? 'Saved profile unavailable' : schedule.profileName || 'Saved crawl profile'
    : schedule.profileAvailable === false ? 'Site default unavailable'
      : schedule.profileName ? 'Site default · ' + schedule.profileName : 'Site default · saved audit fallback');
  let score = $derived(schedule.alerts?.scoreDrop ?? 0);
  let pages = $derived(schedule.alerts?.affectedPages ?? 0);
  let minutes = $derived(monitor || 30);
  let profile = $state('');
  let editing = $state(false);
  let busy = $state(false);
  const outcomes = {
    running: t('Running'), completed: t('Completed'), failed: t('Failed'), cancelled: t('Cancelled'),
    interrupted: t('Interrupted'), missed: t('Missed'),
  };
  const tones = { completed: 'positive', running: 'positive', failed: 'negative', missed: 'warning', interrupted: 'warning' };
  function submit(event, change, key) {
    event.preventDefault();
    mutate(schedule, change, key);
  }
</script>

{#snippet date(value)}
  {#if value && Number.isFinite(Date.parse(value))}<time datetime={value}>{formatDate(value)}</time>{:else}—{/if}
{/snippet}
{#snippet action(label, key, change)}
  <button class="button lib-small-button" type="button" aria-label={label + ' for ' + domain}
    data-schedule-control={id + '-' + key} aria-disabled={changing || undefined} onclick={() => mutate(schedule, change, key)}>{label}</button>
{/snippet}

<article class="lib-schedule-row" aria-label={'Schedule for ' + domain}>
  <div class="lib-schedule-top">
    <div class="lib-identity">
      <span class="lib-site-icon" aria-hidden="true"><Icon name="clock" size={17} /></span>
      <div>
        <h3><a href={pathFor('/sites', {domain})} class="lib-strong-link">{domain}</a></h3>
        <p class="lib-meta">{schedule.url}</p>
        <p class="lib-meta">
          {#if monitor}
            {t('Last successful check ·')} {@render date(schedule.lastCheck)} · {observation || (schedule.lastCheck ? 'Outside recent runs' : 'Awaiting first check')}
            {#if runs[0] && !runs[0].monitorResult} {t('· Check recent runs for gaps')}{/if}
          {:else}{profileText}{/if}
        </p>
      </div>
    </div>
    <div class="lib-schedule-facts">
      {#if tracked}
        <a href={pathFor('/activity', {run: tracked.runId})}><span class="pill lib-pill" data-tone="positive">{t('Running')}</span></a>
      {:else}<span class="pill lib-pill" data-tone={scheduleState.tone}>{scheduleState.label}</span>{/if}
      <span class="lib-meta">{#if enabled && nextAt}{t('Next run')} {@render date(nextAt)}{:else}{t('Cadence')} {frequency}{/if}</span>
    </div>
  </div>
  {#if monitor && /(?:New|Recovered) ·/.test(observation)}<strong>{t('Page changed. Review recent runs.')}</strong>{/if}
  {#if !monitor}
    {#if runs[0]?.alert}<strong>{t('Regression alert in the latest run. Review recent runs.')}</strong>{/if}
    <details class="lib-run-history schedule-profile-controls" data-schedule={'profile-' + id} ontoggle={event => { if (event.currentTarget.open) editing = true; }}>
      <summary data-schedule-control={id + '-profile'}>{t('Change crawl profile')}</summary>
      {#if editing}
        <form class="schedule-profile-editor" onsubmit={event => submit(event, binding(profile), 'profile')}>
          <ScheduleProfile url={schedule.sourceUrl || schedule.url} {original} bind:value={profile} bind:busy disabled={changing}>
            <button type="submit" class="button lib-small-button" disabled={changing || busy || profile === original}>{t('Save schedule profile')}</button>
          </ScheduleProfile>
        </form>
      {/if}
    </details>
    <details class="lib-run-history" data-schedule={'alerts-' + id}>
      <summary data-schedule-control={id + '-alerts'}>{t('Local regression alerts ·')} {t(schedule.alerts ? 'On' : 'Off')}</summary>
      <form class="schedule-profile-editor" onsubmit={event => submit(event, {alerts:{ scoreDrop:score, affectedPages:pages }}, 'alerts')}>
        <p class="muted">{t('Alert when either minimum is reached. Zero disables that threshold. Results stay on this device.')}</p>
        <div class="row">
          <label class="field lib-field"><span class="label">{t('Score drop')}</span><input type="number" min="0" max="100" required bind:value={score} /></label>
          <label class="field lib-field"><span class="label">{t('Affected URLs')}</span><input type="number" min="0" max="4294967295" required bind:value={pages} /></label>
          <button type="submit" class="button lib-small-button" disabled={changing}>{t('Save alert thresholds')}</button>
        </div>
      </form>
    </details>
  {/if}
  <details class="lib-run-history" data-schedule={'monitor-' + id}>
    <summary>{monitor ? 'Change interval' : 'Monitor one page instead'}</summary>
    <form class="stack" onsubmit={event => submit(event, {monitorMinutes:minutes}, 'frequency')}>
      <MonitorTiming {enabled} url={schedule.sourceUrl} bind:minutes />
      <button type="submit" class="button lib-small-button" disabled={changing}>{monitor ? 'Save interval' : 'Switch to page monitor'}</button>
    </form>
  </details>
  <details class="lib-run-history" data-schedule={id}>
    <summary>{t('Recent runs (')}{runs.length})</summary>
    {#if runs.length}
      <Table title={'Recent runs for ' + domain} headings={[['Due'],['Outcome'],['Change from baseline'],['Saved report']]}>
        {#each runs as run}
          <tr>
            <td>{@render date(run.dueAt)}</td>
            <td><span class="pill lib-pill" data-tone={tones[run.status] ?? 'neutral'}>
              {run.status === 'missed' && run.missedCount ? counted(run.missedCount, 'missed run') : outcomes[run.status] || run.status}
            </span></td>
            <td><div class="lib-run-evidence">
              {#if run.alert}
                <details>
                  <summary>{t('Regression alert ·')} {counted(run.alert.affectedPages, 'affected URL')}</summary>
                  <a href={reportHref(run.baselineId)}>{t('Baseline report')}</a>
                  <p>{t('Up to 20 verified changes, failures first.')}</p>
                  {#each run.alert.examples as item}
                    <p>{item.rule} · {item.before} → {item.after} · <a href={reportHref(run.auditId) + '#crawl-url=' + encodeURIComponent(item.url)}>{item.url}</a></p>
                  {/each}
                </details>
              {/if}
              {#if run.monitorResult}{run.monitorResult}
              {:else if run.status === 'completed' && (!run.baselineId || !run.auditId)}<span>{t('Comparable evidence unavailable')}</span>{/if}
              {#if run.error}<p class="muted">{run.error}</p>{/if}
              {#if run.baselineId && Number.isFinite(run.scoreDelta)}<span>{magnitude(run.scoreDelta)} {t('points')}</span>{/if}
              {#if Number.isFinite(run.regressedRules)}<span>{counted(run.regressedRules, 'regressed rule')}</span>{/if}
            </div></td>
            <td>{#if run.auditId}<a class="lib-strong-link" href={reportHref(run.auditId)}>{t('Open report')}</a>{:else}—{/if}</td>
          </tr>
        {/each}
      </Table>
    {:else}<p class="lib-state muted">{t('This crawl has no run history yet.')}</p>{/if}
  </details>
  <div class="lib-schedule-actions">
    {@render action(monitor ? 'Switch to daily crawl' : 'Switch to ' + following, 'frequency', { intervalHours: following === 'daily' ? 24 : 168 })}
    {@render action(enabled ? t('Pause schedule') : t('Resume schedule'), 'enabled', { enabled: !enabled })}
  </div>
</article>
