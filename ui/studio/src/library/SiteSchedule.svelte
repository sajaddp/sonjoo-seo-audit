<script>
  import { t } from '../../../workbench/locale.js';
  import { api, formatDate } from '../../../workbench/core.js';
  let { domain } = $props();

  async function load() {
    const schedules = (await api('/api/schedules')).filter(item => item.domain === domain);
    if (!schedules.length) return;
    const next = schedules.filter(item => item.enabled && Number.isFinite(Date.parse(item.nextAt)))
      .sort((a, b) => Date.parse(a.nextAt) - Date.parse(b.nextAt))[0];
    const active = schedules.filter(item => item.enabled).length;
    const first = next ?? schedules.find(item => item.enabled) ?? schedules[0];
    return { next, active, total: schedules.length,
      cadence: first.monitorMinutes ? first.monitorMinutes + ' min' : t(first.intervalHours === 24 ? 'Daily' : 'Weekly') };
  }
</script>

<span class="lib-meta" role="status">
  {#await load()}{t('Checking schedule…')}
  {:then data}
    {#if data}
      <strong>{data.next ? 'Next audit ' : data.active ? 'Next audit time unavailable' : 'Audits paused'}</strong>
      {#if data.next}<time datetime={data.next.nextAt}>{formatDate(data.next.nextAt)}</time>{/if} · {data.cadence}
      {#if data.total > 1} · {data.active} {t('active ·')} {data.total - data.active} {t('paused')}{:else if data.active} {t('· Active')}{/if}
    {:else}{t('No audits scheduled')}{/if}
  {:catch}{t('Could not load the audit schedule.')}{/await}
</span>
