<script>
  import { tick } from 'svelte';
  import { api } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import Looker from '../integrations/Looker.svelte';

  let { audit } = $props();
  let intervalHours = $state(24);
  let busy = $state(false);
  let scheduled = $state(false);
  let message = $state('');
  let button;

  async function create() {
    if (busy || scheduled) return;
    busy = true;
    message = t('Creating schedule…');
    try {
      await api('/api/schedules', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ auditId: audit, intervalHours }) });
      scheduled = true;
      message = t(intervalHours === 24 ? 'The first crawl is scheduled for tomorrow.'
        : 'The first crawl is scheduled for one week from now.');
    } catch (error) {
      message = error.message;
    } finally {
      busy = false;
      await tick();
      if (!scheduled) button?.focus();
    }
  }
</script>

<details class="report-disclosure" id="report-schedule">
  <summary>{t('Schedule this crawl')}</summary>
  <p>{t('The schedule follows an available linked-page default or starts with settings from this audit. Keep Sonjoo open at the scheduled time.')}</p>
  <div class="report-schedule-controls">
    <label class="field" for="report-schedule-interval">
      <span>{t('Repeat')}</span>
      <select name="intervalHours" id="report-schedule-interval" bind:value={intervalHours} disabled={busy || scheduled}>
        <option value={24}>{t('Daily')}</option>
        <option value={168}>{t('Weekly')}</option>
      </select>
    </label>
    <button type="button" class="button primary" disabled={busy || scheduled} onclick={create} bind:this={button}>
      {t(scheduled ? 'Scheduled' : 'Create schedule')}
    </button>
    <a href="/schedules">{t('Manage schedules')}</a>
  </div>
  <p role="status" class="report-inline-status">{message}</p>
  <details><Looker {audit}/></details>
</details>
