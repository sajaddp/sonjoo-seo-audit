<script>
  import { t } from '../../../workbench/locale.js';
  import { api, formatDate, counted, reportHref } from '../../../workbench/core.js';
  import { checklist } from '../../../workbench/tools.js';
  import { profileHref } from '../../../workbench/profiles.js';
  import { loadTrend, pathFor, websiteOrigin, siteMenu, siteSchedule } from '../../../workbench/library.js';
  import LatestAudit from '../start/LatestAudit.svelte';
  import Icon from '../Icon.svelte';

  let { domain } = $props();
  let origin = $state('');
  async function load() {
    const site = (await api('/api/domains')).find(row => row.domain === domain);
    if (!site?.latest) return;
    origin = websiteOrigin(site.latest.startUrl);
    siteMenu(domain, t('Overview'), origin);
    const tools = [['Issues','issues','#fix-queue'],['All checks','check','#report-findings']];
    if (site.latest.hasCrawlInventory) tools.push(['Pages','book','#crawl-explorer'],['Architecture','scope-crawl','#site-architecture']);
    tools.push(['Search Console','search','#search-console']);
    return { ...site, report: reportHref(site.latest.auditId), tools };
  }
  let pending = $state.raw(load());
</script>
<header class="page-header">
  <div class="page-heading"><h1>{domain}</h1><p class="page-description">{t('Site overview')}</p></div>
  <div class="page-actions">
    <a class="button" href="/sites">{t('All sites')}</a>
    {#if origin}<a class="button primary" href={pathFor('/run',{url:origin})}>{t('New audit')}</a>{/if}
  </div>
</header>
<div>
  {#await pending}
    <p class="lib-state muted" role="status">{t('Loading site…')}</p>
  {:then site}
    {#if !site}
      <div class="empty-state"><h2>{t('Site unavailable')}</h2><p>{t('No completed audits for this domain.')}</p><a href="/sites">{t('All sites')}</a></div>
    {:else}
      <section class="project-latest">
        <header class="lib-panel-head">
          <div><h2>{t('Latest audit')}</h2>
            <span class="lib-meta"><time datetime={site.latest.startedAt}>{formatDate(site.latest.startedAt)}</time> · {counted(site.latest.pagesAudited,'page')}</span>
          </div>
          <a class="button" href={site.report}>{t('Open report')}</a>
        </header>
        <bdi dir="ltr" class="project-url">{site.latest.startUrl || domain}</bdi>
        <div class="project-tools">
          {#each site.tools as [label,symbol,hash]}
            <a href={site.report + hash} class="project-tool"><Icon name={symbol} size={17}/>{t(label)}</a>
          {/each}
        </div>
      </section>
      <div><LatestAudit audit={site.latest}/></div>
      <section class="lib-trend">
        <div class="lib-panel-head"><h2>{t('Score history')}</h2><a href={pathFor('/history',{domain})}>{counted(site.auditCount,'audit')}</a></div>
        <div {@attach node => { loadTrend(domain,node); }}></div>
      </section>
      <div class="lib-panel-head">
        <span class="lib-meta" role="status" {@attach node => { siteSchedule(node,domain); }}>{t('Checking schedule…')}</span>
        <a class="button" href={pathFor('/schedules',{domain})}>{t('Manage schedules')}</a>
      </div>
      <div {@attach node => { node.replaceChildren(checklist(domain)); }}></div>
      <div class="project-settings">
        <a class="button" href={profileHref(origin || '')}>{t('Crawl profiles')}</a>
        <a class="button" href="/logs">{t('Open log projects')}</a>
        <span class="muted">{t('Log projects can include multiple sites.')}</span>
      </div>
    {/if}
  {:catch error}
    <div class="lib-state lib-state-error">
      <p role="alert">{t('Could not load site.')} {error.message}</p><button onclick={() => pending = load()}>{t('Try again')}</button>
    </div>
  {/await}
</div>
