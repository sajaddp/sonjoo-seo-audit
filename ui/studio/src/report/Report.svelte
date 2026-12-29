<script>
  import { loadReport } from '../../../workbench/report.js';
  import { t } from '../../../workbench/locale.js';
  import RouteError from '../RouteError.svelte';
  import ReportView from './ReportView.svelte';

  let { route } = $props();
  let request = $state.raw();
  function retry() {
    request = loadReport(route);
  }
  retry();
</script>

{#await request}
  <p class="route-loading" role="status" aria-busy="true">{t('Opening report…')}</p>
{:then model}
  <ReportView {...model}/>
{:catch error}
  <RouteError {error} {retry} retained={route.retained}/>
{/await}
