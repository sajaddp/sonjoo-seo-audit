<script>
  import { t } from '../../../workbench/locale.js';
  import { api } from '../../../workbench/core.js';
  import { pathFor } from '../../../workbench/library.js';
  import ScheduleManager from './ScheduleManager.svelte';
  import DomainFilter from './DomainFilter.svelte';
  const initialSchedules = api('/api/schedules');
  const params = new URLSearchParams(location.search);
  const domain = params.get('domain') || '';
  const state = ['active','paused'].includes(params.get('state')) ? params.get('state') : '';
</script>

<header class="page-header">
  <div class="page-heading"><h1>{t('Schedules')}</h1></div>
  <div class="page-actions"><a class="button" href="/activity">{t('Activity')}</a></div>
</header>
<section class="panel lib-panel" aria-labelledby="monitoring-title">
  <div class="lib-panel-head">
    <h2 id="monitoring-title" tabindex="-1">{t('Scheduled crawls')}</h2>
    <a href={pathFor('/history',{domain})}>{t('Browse reports')}</a>
  </div>
  <p class="lib-monitor-description muted">{t('Sonjoo must be running when a crawl is due. A run delayed by five minutes or more is recorded as missed.')}</p>
  <DomainFilter {domain} {state} {initialSchedules} schedule/>
  <div><ScheduleManager {domain} {state} {initialSchedules} /></div>
</section>
