<script>
  import { onMount, tick } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { api, scoreHeadlineWithheld } from '../../../workbench/core.js';
  import { pathFor, websiteOrigin, PAGE_SIZE } from '../../../workbench/library.js';
  import Table from './Table.svelte';
  import SiteRow from './SiteRow.svelte';
  const params = new URLSearchParams(location.search);
  const sorters = {
    recent: null,
    domain: (a,b) => a.domain.localeCompare(b.domain),
    score: (a,b) => (scoreHeadlineWithheld(a.latest) ? Infinity : a.latest?.overallScore ?? Infinity)
      - (scoreHeadlineWithheld(b.latest) ? Infinity : b.latest?.overallScore ?? Infinity),
    change: (a,b) => (a.scoreDelta ?? Infinity) - (b.scoreDelta ?? Infinity)
  };
  const labels = {recent:'Most recent', domain:'Domain A–Z', score:'Lowest score', change:'Lowest score difference'};
  const states = {'':'All schedules',active:'Active',paused:'Paused',none:'Unscheduled'};
  let order = $state(Object.hasOwn(sorters,params.get('sort')) ? params.get('sort') : 'recent');
  let filter = $state(Object.hasOwn(states,params.get('state')) ? params.get('state') : '');
  let search = $state(params.get('q') || '');
  let loading = $state(true);
  let domains = $state.raw([]);
  let schedules = $state.raw(null);
  let failure = $state(null);
  let monitoringError = $state(null);
  let visible = $state(PAGE_SIZE);
  let input, slot;

  const matching = $derived.by(() => {
    const query = search.trim().toLocaleLowerCase();
    const sites = domains.filter(({domain, latest}) => {
      const schedule = schedules?.get(websiteOrigin(latest?.startUrl));
      return domain.toLocaleLowerCase().includes(query) && (!schedules || !filter
        || (filter === 'active' && schedule?.enabled) || (filter === 'paused' && schedule && !schedule.enabled)
        || (filter === 'none' && !schedule));
    });
    if (sorters[order]) sites.sort(sorters[order]);
    return sites;
  });
  const total = $derived(domains.reduce((sum,item) => sum + item.auditCount,0));
  const active = $derived(schedules ? [...schedules.values()].filter(item => item.enabled).length : '—');

  async function load() {
    loading = true;
    failure = monitoringError = null;
    const [portfolio, monitoring] = await Promise.allSettled([api('/api/domains'),api('/api/schedules')]);
    loading = false;
    if (portfolio.status === 'rejected') { failure = portfolio.reason; return; }
    domains = portfolio.value;
    schedules = monitoring.status === 'fulfilled' ? new Map(monitoring.value
      .map(s => [s.origin || websiteOrigin(s.url),s]).filter(([origin]) => origin)) : null;
    if (!schedules) monitoringError = monitoring.reason;
  }
  onMount(() => { load(); });

  function apply() {
    visible = PAGE_SIZE;
    history.replaceState(null,'',pathFor('/sites',{q:search.trim(),sort:order==='recent'?'':order,state:filter}) + location.hash);
  }
  async function more() {
    const first = visible;
    visible += PAGE_SIZE;
    await tick();
    slot.querySelectorAll('.lib-identity .lib-strong-link')[first]?.focus();
  }
</script>

<header class="page-header">
  <div class="page-heading"><h1>{t('Sites')}</h1></div>
  <div class="page-actions">
    <a href="/sites?profileSite=#crawl-profiles" class="button">{t('Manage crawl profiles')}</a>
    <a href="/run" class="button primary">{t('Audit a site')}</a>
  </div>
</header>
{#if domains.length}
  <dl class="lib-summary" aria-label={t('Portfolio totals')}>
    {#each [['Audited domains',domains.length],['Audits excluding validations',total],['Active schedules',active]] as [label,value]}
      <div><dt>{t(label)}</dt><dd>{value}</dd></div>
    {/each}
  </dl>
{/if}
<section class="panel lib-panel" aria-labelledby="portfolio-title">
  <div class="lib-panel-head"><h2 id="portfolio-title">{t('Site portfolio')}</h2>
    <p role="status" class="lib-results-count muted">{!loading && !failure ? t(domains.length === 1 ? '{shown} of {total} site' : '{shown} of {total} sites',{shown:matching.length,total:domains.length}) : ''}</p>
  </div>
  <div class="lib-toolbar">
    <label class="field lib-field"><span class="label">{t('Search domains')}</span>
      <input type="search" bind:this={input} placeholder={t('Search domains')} disabled={loading || !!failure} value={search} oninput={e => {search=e.currentTarget.value; apply();}}/></label>
    <label class="field lib-field"><span class="label">{t('Sort sites')}</span>
      <select disabled={loading || !!failure} value={order} onchange={e => {order=e.currentTarget.value; apply();}}>
        {#each Object.entries(labels) as [value,label]}<option {value}>{t(label)}</option>{/each}
      </select></label>
    <label class="field lib-field"><span class="label">{t('Schedule state')}</span>
      <select disabled={loading || !schedules} value={filter} onchange={e => {filter=e.currentTarget.value; apply();}}>
        {#each Object.entries(states) as [value,label]}<option {value}>{t(label)}</option>{/each}
      </select></label>
  </div>
  {#if failure || monitoringError}
    <div class="lib-state lib-state-error">
      <p role="alert"><strong>{t(failure?'Could not load sites.':'Could not load monitoring states.')}</strong> {(failure || monitoringError).message}</p>
      <button onclick={load}>{t('Try again')}</button>
    </div>
  {/if}
  <div bind:this={slot} class="lib-content-slot" aria-busy={loading}>
    {#if loading}<p class="lib-state muted" role="status">{t('Loading audited sites…')}</p>
    {:else if !failure}
      {#if !domains.length}
        <div class="empty-state"><h2>{t('No audited sites yet')}</h2><p>{t('Run an audit and save its report to add a domain to this portfolio.')}</p>
          <a href="/run" class="button primary">{t('Start an audit')}</a></div>
      {:else if !matching.length}
        <div class="empty-state"><h2>{t('No sites match these filters')}</h2><p>{t('Try another domain or clear the monitoring filter.')}</p>
          <button onclick={() => {search=filter=''; apply(); input.focus();}}>{t('Clear filters')}</button></div>
      {:else}
        {#if matching.some(site=>Number.isFinite(site.scoreDelta))}
          <p class="lib-comparison-note muted">{t('Check audit scope and settings before interpreting score differences.')}</p>
        {/if}
        <Table title={t('Site portfolio')} type="lib-sites-table" headings={[[ 'Domain','lib-primary-cell'],['Latest score','lib-nowrap'],['Score difference'],['Reports'],['Schedule'],['Action','lib-end']]}>
          {#each matching.slice(0,visible) as site (site.domain)}<SiteRow {site} {schedules}/>{/each}
        </Table>
        {#if matching.length > visible}<button class="lib-more" onclick={more}>{t('Show more sites')}</button>{/if}
      {/if}
    {/if}
  </div>
</section>
