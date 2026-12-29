<script>
  import { t } from '../../../workbench/locale.js';
  import { api } from '../../../workbench/core.js';
  import { siteMenu, pathFor, websiteOrigin } from '../../../workbench/library.js';

  let { domain, initialSchedules = null, schedule = false, state: status = '' } = $props();
  let picker;
  let failure = $state(null);
  let choices = $state.raw([]);
  let pending = $state(true);
  async function load(initial = initialSchedules) {
    pending = true;
    failure = null;
    const [portfolio,monitoring] = await Promise.allSettled([api('/api/domains'),schedule ? initial ?? api('/api/schedules') : null]);
    const domains = portfolio.value ?? [];
    const items = new Set([...domains,...(monitoring.value ?? [])].map(item => item.domain));
    if (domain) {
      items.add(domain);
      const origin = websiteOrigin(domains.find(item => item.domain === domain)?.latest?.startUrl);
      siteMenu(domain, t(schedule?'Schedules':'Audit history'),origin);
    }
    if (portfolio.status === 'rejected' && (!schedule || monitoring.status === 'rejected')) failure = portfolio.reason;
    choices = [...items].sort((a,b)=>a.localeCompare(b));
    pending = false;
  }
  load();
  const go = (value,status) => location.assign(pathFor(schedule?'/schedules':'/history',{domain:value,state:status}));
</script>
<div class="lib-toolbar">
  <label class="field lib-field"><span class="label">{t(schedule?'Monitoring domain':'Domain')}</span>
    <select bind:this={picker} disabled={pending || !choices.length} onchange={() => go(picker.value,status)}>
      <option value="">{t('All domains')}</option>
      {#each choices as item}<option value={item} selected={item===domain}>{item}</option>{/each}
    </select>
  </label>
  {#if schedule}
    <label class="field lib-field"><span class="label">{t('Schedule status')}</span>
      <select value={status} onchange={event => go(pending ? domain : picker.value,event.currentTarget.value)}>
        <option value="">{t('All schedules')}</option><option value="active">{t('Active')}</option><option value="paused">{t('Paused')}</option>
      </select>
    </label>
  {:else if domain}
    <a class="button lib-small-button" href={pathFor('/schedules',{domain})}>{t('Schedules for this domain')}</a>
  {/if}
</div>
{#if failure}
  <div class="lib-state lib-state-error"><p role="alert">{t('Could not load domains.')} {failure.message}</p><button onclick={() => load(null)}>{t('Try again')}</button></div>
{/if}
