<script>
  import { onMount, tick, untrack } from 'svelte';
  import { api, formatDate } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { PAGE_SIZE, pathFor, websiteOrigin, binding } from '../../../workbench/library.js';
  import MonitorTiming from './MonitorTiming.svelte';
  import ScheduleProfile from './ScheduleProfile.svelte';

  let { available, initialDomain, scheduledOrigins, created } = $props();
  let domain = $state(untrack(() => available.some(row => row.domain === initialDomain) ? initialDomain : ''));
  let auditId = $state('');
  let profile = $state('default');
  let interval = $state('24');
  let minutes = $state(30);
  let saving = $state(false);
  let loading = $state(false);
  let busy = $state(false);
  let error = $state('');
  let retry = $state(false);
  let more = $state(false);
  let reports = $state.raw([]);
  let serial = 0;
  let offset = 0;
  let report;
  const url = $derived(reports.find(row => row.auditId === auditId)?.startUrl);
  const disabled = $derived(saving || loading || busy || !auditId);

  async function load(append = false) {
    const request = ++serial;
    loading = !!domain;
    error = '';
    retry = false;
    if (!append) {
      auditId = '';
      reports = [];
      more = false;
      offset = 0;
    }
    if (!domain) return;
    try {
      const rows = await api(pathFor('/api/audits', { domain, status: 'completed', includeValidation: 'false',
        limit: PAGE_SIZE, offset: String(offset) }));
      if (serial !== request) return;
      const known = new Map(reports.map(row => [row.auditId, row]));
      for (const row of rows) {
        if (!known.has(row.auditId) && !scheduledOrigins.has(websiteOrigin(row.startUrl))) known.set(row.auditId, row);
      }
      reports = [...known.values()];
      offset += rows.length;
      more = rows.length >= PAGE_SIZE;
    } catch (failure) {
      if (serial !== request) return;
      error = 'Could not load reports. ' + failure.message;
      more = retry = true;
    } finally { if (serial === request) loading = false; }
  }
  onMount(() => { load(); });

  async function save(event) {
    event.preventDefault();
    if (disabled) return;
    const cadence = interval === 'monitor'
      ? { intervalHours: 24, monitorMinutes: minutes, profileMode: 'frozen' }
      : { intervalHours: Number(interval), ...binding(profile) };
    saving = true;
    error = '';
    try {
      const detail = await api('/api/audits/' + encodeURIComponent(auditId));
      if (detail.result?.extras?.crawlIndex?.scope?.mode === 'list') {
        throw new Error('Choose a saved website audit. URL-list audits can’t start a recurring website crawl.');
      }
      await api('/api/schedules', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ auditId, ...cadence }) });
      await created(domain);
    } catch (failure) {
      error = failure.message;
      if (document.activeElement === document.body) tick().then(() => report?.focus());
    } finally { saving = false; }
  }
</script>

<form class="lib-new-schedule-form" onsubmit={save}>
  <div class="lib-schedule-form-fields">
    <label class="field lib-field"><span class="label">{t('Domain to schedule')}</span>
      <select aria-label={t('Domain to schedule')} value={domain} disabled={saving} onchange={event => { domain = event.currentTarget.value; load(); }}>
        <option value="">{t('Choose a domain')}</option>
        {#each available as item}<option value={item.domain}>{item.domain}</option>{/each}
      </select>
    </label>
    <label class="field lib-field"><span class="label">{t('Saved audit')}</span>
      <select aria-label={t('Saved audit')} bind:this={report} bind:value={auditId} disabled={saving || !reports.length} onchange={() => error = ''}>
        <option value="">{t('Choose a report')}</option>
        {#each reports as item (item.auditId)}
          <option value={item.auditId}>{formatDate(item.startedAt)} · #{item.auditId.split('-').at(-1)} · {item.startUrl}</option>
        {/each}
      </select>
    </label>
    <label class="field lib-field"><span class="label">{t('Frequency')}</span>
      <select aria-label={t('Frequency')} disabled={saving} bind:value={interval}>
        <option value="24">{t('Daily')}</option><option value="168">{t('Weekly')}</option><option value="monitor">{t('Page monitor')}</option>
      </select>
    </label>
  </div>
  <div class="schedule-profile-field" hidden={interval === 'monitor'}>
    <ScheduleProfile {url} bind:value={profile} bind:busy disabled={saving} />
  </div>
  {#if interval === 'monitor'}<MonitorTiming bind:minutes {url} disabled={saving} />{/if}
  <p role="status" class="lib-form-notice muted">
    {#if loading}{t('Loading saved audits…')}
    {:else if domain && !reports.length && !error}{t('No completed reports from an unscheduled website origin are shown.')}{/if}
  </p>
  {#if error}<p role="alert" class="lib-form-notice lib-error-copy">{error}</p>{/if}
  <div class="row lib-form-actions">
    <button type="submit" class="button primary" {disabled}>{saving ? t('Creating schedule…') : t('Create schedule')}</button>
    {#if more}
      <button type="button" class="button lib-small-button" aria-disabled={loading || saving} onclick={() => !loading && !saving && load(true)}>
        {retry ? 'Retry loading reports' : t('Load older reports')}
      </button>
    {/if}
  </div>
</form>
