<script>
  import { onMount, tick } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { t } from '../../../workbench/locale.js';
  import { api } from '../../../workbench/core.js';
  import { subscribeRun } from '../../../workbench/live.js';
  import { pathFor, websiteOrigin } from '../../../workbench/library.js';
  import Icon from '../Icon.svelte';
  import NewSchedule from './NewSchedule.svelte';
  import ScheduleRow from './ScheduleRow.svelte';

  let { domain, state: filter, initialSchedules } = $props();
  let open = $state(location.hash === '#new-schedule');
  let summary, list;
  let form = $state.raw(null);
  let rows = $state.raw(null);
  let issue = $state.raw(null);
  let status = $state('');
  let runState = $state.raw(null);
  let loading = $state(true);
  let serial = 0;
  let pending = false;
  let snapshot = '';
  const changing = new SvelteSet();
  const scoped = $derived((rows ?? []).filter(item => !domain || item.domain === domain));
  const visible = $derived(scoped.filter(item => filter === 'active' ? item.enabled : filter === 'paused' ? !item.enabled : true));
  const active = $derived(scoped.filter(item => item.enabled).length);

  async function load(quiet = false, focusKey, initial = null) {
    if (pending && quiet) return false;
    const request = ++serial;
    pending = true;
    if (!quiet) loading = true;
    try {
      const schedules = await (initial ?? api('/api/schedules'));
      if (request !== serial) return true;
      const value = JSON.stringify(schedules);
      if (value !== snapshot) {
        rows = schedules;
        snapshot = value;
      }
      if (!quiet || issue?.load) issue = null;
      await tick();
      if (focusKey && document.activeElement === document.body) {
        const control = [...list.querySelectorAll('[data-schedule-control]')].find(item => item.dataset.scheduleControl === focusKey);
        (control ?? document.getElementById('monitoring-title'))?.focus({ preventScroll: true });
      }
      return true;
    } catch (failure) {
      if (request !== serial) return true;
      if (!quiet || !rows) issue = { title: t('Could not load schedules.'), failure, retry: () => load(), load: true };
      return false;
    } finally {
      if (request === serial) pending = loading = false;
    }
  }

  async function mutate(schedule, change, control) {
    if (changing.has(schedule.id)) return;
    changing.add(schedule.id);
    issue = null;
    status = 'Updating the schedule for ' + schedule.domain + '…';
    try {
      await api('/api/schedules/' + encodeURIComponent(schedule.id), {
        method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(change),
      });
      status = await load(false, schedule.id + '-' + control)
        ? 'Schedule for ' + schedule.domain + ' updated.'
        : 'The schedule was updated. Refresh to see the latest settings.';
    } catch (failure) {
      status = '';
      issue = { title: 'Could not update the schedule.', failure, retry: () => mutate(schedule, change, control) };
    } finally { changing.delete(schedule.id); }
  }

  async function prepare() {
    const [available, schedules] = await Promise.all([api('/api/domains'), api('/api/schedules')]);
    return { available, scheduledOrigins: new Set(schedules.map(schedule => schedule.origin || websiteOrigin(schedule.url))) };
  }

  function toggle(event) {
    if (event.currentTarget.open) form ??= prepare();
    else if (location.hash === '#new-schedule') history.replaceState(null, '', location.pathname + location.search);
  }

  async function created(selected) {
    open = false;
    form = null;
    await load();
    status = 'Schedule created for ' + selected + '.';
    summary.focus({ preventScroll: true });
  }

  onMount(() => {
    load(false, null, initialSchedules);
    const unsubscribe = subscribeRun(run => {
      const now = run?.source === 'schedule' && run.status === 'running' ? run : null;
      if (now?.runId === runState?.runId) return;
      runState = now;
      load(true);
    });
    const timer = setInterval(() => { if (!document.hidden && !changing.size) load(true); }, 15000);
    return () => { serial++; clearInterval(timer); unsubscribe(); };
  });
</script>

<details class="lib-new-schedule" id="new-schedule" bind:open ontoggle={toggle}>
  <summary bind:this={summary}><Icon name="plus" size={16} />{t('Create a schedule')}</summary>
  <div>
    {#if form}
      {#await form}
        <p class="lib-state muted" role="status">{t('Loading saved domains…')}</p>
      {:then data}
        {#if data.available.length}
          <NewSchedule {...data} initialDomain={domain} {created} />
        {:else}
          <div class="lib-new-schedule-form">
            <div class="row"><span>{t('Save a website audit before scheduling a crawl.')}</span><a href="/run?crawl=true">{t('Set up a website audit')}</a></div>
          </div>
        {/if}
      {:catch error}
        <div class="lib-state lib-state-error">
          <p role="alert"><strong>{t('Could not load available domains.')}</strong> {error.message}</p>
          <button type="button" class="button" onclick={() => form = prepare()}>{t('Try again')}</button>
        </div>
      {/await}
    {/if}
  </div>
</details>
<p class="muted lib-monitor-summary" role="status">
  {#if rows}{t('{active} active · {paused} paused', { active, paused: scoped.length - active })}{/if}
</p>
<p class="lib-form-notice muted" role="status">{status}</p>
{#if issue}
  <div class="lib-state lib-state-error">
    <p role="alert"><strong>{issue.title}</strong> {issue.failure.message}</p>
    <button type="button" class="button" onclick={issue.retry}>{t('Try again')}</button>
  </div>
{/if}
<div class="lib-schedule-list" aria-busy={loading} bind:this={list}>
  {#if rows}
    {#each visible as schedule (schedule.id)}
      <ScheduleRow {schedule} {runState} {mutate} changing={changing.has(schedule.id)} />
    {:else}
      <div class="empty-state">
        <h2>{t(scoped.length ? filter === 'paused' ? 'No paused schedules' : 'No active schedules' : 'No scheduled crawls')}</h2>
        <p>{t(scoped.length ? 'Choose another monitoring status to see more schedules.' : 'Set up a recurring crawl from a saved website audit.')}</p>
        {#if scoped.length}<a href={pathFor('/schedules', { domain })} class="button">{t('Show all schedules')}</a>{/if}
      </div>
    {/each}
  {:else if loading}<p class="lib-state muted" role="status">{t('Loading scheduled crawls…')}</p>{/if}
</div>
