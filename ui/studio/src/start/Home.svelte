<script module>
  import { isolateLtr, t } from '../../../workbench/locale.js';

  export function scoreHistoryTitle(domain, count) {
    return t(count === 1 ? '{domain} · {count} scored audit' : '{domain} · {count} scored audits', {
      domain: isolateLtr(domain), count,
    });
  }
</script>

<script>
  import { onMount } from 'svelte';
  import Score from '../library/Score.svelte';
  import ScoreChart from '../library/ScoreChart.svelte';
  import { api, chartPoints, domainTrendPath, formatDate, historyScoreNote, reportHref, scoringModelLabel } from '../../../workbench/core.js';
  import { subscribeRun } from '../../../workbench/live.js';
  import Icon from '../Icon.svelte';
  import SiteMark from '../SiteMark.svelte';
  import DataTable from './DataTable.svelte';
  import AuditStamp from '../library/AuditStamp.svelte';
  import LatestAudit from './LatestAudit.svelte';
  import Operations from './Operations.svelte';

  const reportTitle = audit => audit.startUrl || audit.domain || t('Saved audit');
  const filterDomain = () => new URLSearchParams(location.hash.slice(1)).get('site') || '';
  let domain = $state(filterDomain());
  let domains = $state.raw(null);
  let schedules = $state.raw(null);
  let snapshot = $state.raw(null);
  let siteError = $state(false);
  let scheduleError = $state(false);
  let reportError = $state(false);
  let run = $state.raw(null);
  let outcome;
  let domainGeneration = 0;
  let scheduleGeneration = 0;
  let generation = 0;
  let identity;

  const audit = $derived(snapshot?.audit);
  const rows = $derived(snapshot?.rows ?? []);
  const welcome = $derived(snapshot && !rows.length && !domain);
  const report = $derived(audit && reportHref(audit.auditId));
  const historyPoints = $derived(audit && api(domainTrendPath(audit.domain, 8))
    .then(points => ({ points: chartPoints(points), compare: points.length > 1 })));
  const setup = $derived(welcome && import('./Setup.svelte'));

  $effect(() => {
    const link = document.getElementById('project-link');
    if (!link) return;
    link.textContent = domain || t('All sites');
    link.href = domain ? '/sites?' + new URLSearchParams({ domain }) : '/sites';
  });

  function changeScope(value) {
    if (domain === value) return;
    domain = value;
    history.replaceState(null, '', domain ? '/#' + new URLSearchParams({ site: domain }) : '/');
    snapshot = null;
    identity = undefined;
    loadReports();
  }

  async function loadDomains() {
    const request = ++domainGeneration;
    try {
      const response = await api('/api/domains');
      if (request !== domainGeneration) return;
      domains = response;
      siteError = false;
    } catch {
      if (request === domainGeneration) siteError = true;
    }
  }

  async function loadSchedules() {
    const request = ++scheduleGeneration;
    try {
      const response = await api('/api/schedules');
      if (request !== scheduleGeneration) return;
      schedules = response;
      scheduleError = false;
    } catch {
      if (request === scheduleGeneration) scheduleError = true;
    }
  }

  async function loadReports() {
    const request = ++generation;
    const filter = domain ? '&domain=' + encodeURIComponent(domain) : '';
    reportError = false;
    try {
      const rows = await api('/api/audits?limit=6' + filter);
      if (request !== generation) return;
      const audit = rows.find(row => row.source !== 'validation')
        ?? (rows.length ? (await api('/api/audits?limit=1&includeValidation=false' + filter))[0] : null);
      if (request !== generation) return;
      const key = JSON.stringify([rows, audit]);
      if (identity === key) return;
      identity = key;
      snapshot = { rows, audit };
    } catch {
      if (request === generation && !snapshot) reportError = true;
    }
  }

  function refresh() {
    loadDomains();
    loadReports();
    loadSchedules();
  }

  onMount(() => {
    refresh();
    return subscribeRun(next => {
      run = next;
      const complete = run?.status === 'complete' && run.runId + ':' + (run.auditId ?? '');
      if (complete && complete !== outcome) {
        outcome = complete;
        refresh();
      }
    });
  });
</script>

<svelte:window onhashchange={() => changeScope(filterDomain())} onfocus={refresh} onpageshow={event => event.persisted && refresh()} />

{#snippet detail(href, label)}
  <a class="inline-action" {href}>{t(label)}<Icon name="arrow" size={16} /></a>
{/snippet}
{#snippet retry(message, onclick)}
  <div class="overview-feedback"><p role="alert">{t(message)}</p><button type="button" {onclick}>{t('Retry')}</button></div>
{/snippet}
{#snippet historyLinks(compare)}
  {@render detail('/history?' + new URLSearchParams({domain: audit.domain}), 'Score history')}
  {#if compare}{@render detail(report + '#audit-comparison', 'Compare audits')}{/if}
{/snippet}

<header class="page-header" hidden={welcome}>
  <div class="page-heading"><h1>{t('Audit overview')}</h1></div>
  <div class="page-actions">
    <select aria-label={t('Filter audits by site')} hidden={!domain && (!domains || domains.length < 2)}
      value={domain} onchange={event => changeScope(event.currentTarget.value)}>
      <option value="">{t('All sites')}</option>
      {#each domains as item (item.domain)}<option value={item.domain}>{item.domain}</option>{/each}
      {#if domain && !domains?.some(item => item.domain === domain)}<option value={domain}>{domain}</option>{/if}
    </select>
    <div class="overview-mobile-action"><a class="button primary" href="/run"><Icon name="plus" size={17} />{t('New audit')}</a></div>
  </div>
</header>
{#if siteError}{@render retry('Could not load the site list.', loadDomains)}{/if}
{#if setup}
  <div class="studio-setup">
    {#await setup then {default: Setup}}
      <Setup url={new URL(location.href)} welcome />
    {:catch}
      {@render retry('Could not load the audit setup.', () => location.reload())}
    {/await}
  </div>
{/if}

<Operations {run} latestId={audit?.auditId} schedules={schedules ?? []} {scheduleError} {loadSchedules} />

{#if !snapshot || audit || (domain && !rows.length)}
  <div class="overview-board">
    <section class="health-panel" aria-label={t('Latest audit')}>
      {#if reportError}
        {@render retry('Could not open the latest report.', loadReports)}
      {:else if !snapshot}
        <p class="overview-feedback" role="status">{t('Loading latest audit…')}</p>
      {:else if !audit}
        <div class="empty-state">
          <h2>{t('No saved audits for {domain}', { domain })}</h2>
          <p>{t('Choose another site or start an audit.')}</p>
          {@render detail('/', 'All sites')}
        </div>
      {:else}
        {const pageCount = $derived(t(audit.pagesAudited === 1 ? '{count} page checked' : '{count} pages checked', { count: audit.pagesAudited }))}
        <div class="health-current">
          <div class="health-identity">
            <Icon name="sites" size={16} />
            <h2><a href={'/sites?' + new URLSearchParams({domain: audit.domain})}><bdi>{audit.domain || reportTitle(audit)}</bdi></a></h2>
            {#if Number.isFinite(audit.pagesAudited)}
              {#if audit.hasCrawlInventory}<a href={report + '#crawl-explorer?measurement=measured'}>{pageCount}</a>{:else}<span>{pageCount}</span>{/if}
            {/if}
            <time datetime={audit.startedAt}>{formatDate(audit.startedAt)}</time>
          </div>
          <a href={report} class="button">{t('Open report')}<Icon name="arrow" size={16} /></a>
        </div>
        <LatestAudit {audit} />
        {#await historyPoints then trend}
          {#if trend.points.length < 2}<div class="row health-links">{@render historyLinks(trend.compare)}</div>{/if}
        {:catch}
          <p class="muted">{t('Score history is unavailable.')}</p>
        {/await}
      {/if}
    </section>
    {#if historyPoints}
      {#await historyPoints then trend}
        {#if trend.points.length > 1}
          <div class="health-plot">
            <div class="overview-subhead">
              <h3>{scoreHistoryTitle(audit.domain, trend.points.length)}</h3>
              {@render historyLinks(trend.compare)}
            </div>
            <ScoreChart points={trend.points}/>
          </div>
        {/if}
      {:catch}
        <!-- The history error is announced alongside the audit above. -->
      {/await}
    {/if}
  </div>
{/if}

{#if rows.length && !domain}
  <dl class="overview-counts" aria-label={t('All sites')}>
    {#each [
      ['sites', '/sites', 'Audited sites', siteError || !domains ? '—' : domains.length],
      ['reports', '/history', 'Audits excluding validations', siteError || !domains ? '—' : domains.reduce((sum, item) => sum + item.auditCount, 0)],
      ['schedule', '/schedules?state=active', 'Active schedules', scheduleError || !schedules ? '—' : schedules.filter(item => item.enabled).length],
    ] as [icon, href, label, count]}
      <div><dt><Icon name={icon} size={19} /><a {href}>{t(label)}</a></dt><dd>{count}</dd></div>
    {/each}
  </dl>
{/if}

{#if !domain && domains?.length > 1 && !siteError}
  <div class="overview-site-list">
    <section class="overview-sites" aria-labelledby="portfolio-title">
      <header><h2 id="portfolio-title">{t('Latest results by site')}</h2>{@render detail('/sites', 'All sites')}</header>
      <DataTable label={t('Recent sites')} headers={['Site', 'Pages', 'Latest score', 'Change', 'History']}>
        {#each domains.filter(item => item.latest).slice(0, 6) as {domain, latest, scoreDelta, auditCount, scoringModelChanged} (domain)}
          {const href = $derived(reportHref(latest.auditId))}
          {const note = $derived(historyScoreNote(latest, true))}
          <tr>
            <td><a class="site-anchor" href={'/sites?' + new URLSearchParams({ domain })}><SiteMark value={domain} /><bdi>{domain}</bdi></a></td>
            <td>{latest.pagesAudited}<span class="overview-unit">{t(latest.pagesAudited === 1 ? ' page' : ' pages')}</span></td>
            <td><a {href} class={{ uncertain: !!note }}><Score audit={latest} value={latest.overallScore} /></a></td>
            <td>
              {#if Number.isFinite(scoreDelta) && !scoringModelChanged}
                <a href={href + '#audit-comparison'} title={t('Compare scopes and settings before interpreting score changes')}>
                  {isolateLtr((scoreDelta > 0 ? '+' : '') + scoreDelta)}{t(' pts')}
                </a>
              {:else}<span class="muted">{scoringModelChanged ? t('Model changed') : '—'}</span>{/if}
            </td>
            <td><a href={'/history?' + new URLSearchParams({domain})}>{t(auditCount === 1 ? '{count} audit' : '{count} audits', { count: auditCount })}</a></td>
          </tr>
        {/each}
      </DataTable>
    </section>
  </div>
{/if}

{#if rows.length}
  <section class="overview-reports" aria-labelledby="recent-audits-title">
    <header>
      <h2 id="recent-audits-title">{t('Recent reports')}</h2>
      {@render detail('/history' + (domain ? '?domain=' + encodeURIComponent(domain) : ''), 'All reports')}
    </header>
    <div class="overview-report-body">
      <DataTable label={t('Recent audit reports')} headers={['Website', 'Date', 'Pages', 'Score']}>
        {#each rows as row (row.auditId)}
          {const validation = $derived(row.source === 'validation')}
          {const note = $derived(!validation && historyScoreNote(row))}
          <tr>
            <td><div>
              <a href={reportHref(row.auditId) + (validation ? '#fix-validation' : '')}><SiteMark value={reportTitle(row)} /><bdi>{reportTitle(row)}</bdi></a>
              <small class="overview-pages muted">{row.pagesAudited}{t(row.pagesAudited === 1 ? ' page' : ' pages')}</small>
              {#if validation || row.source === 'schedule'}
                <span class="overview-origin muted">{t(validation ? 'Fix validation' : 'Scheduled crawl')}</span>
              {/if}
            </div></td>
            <td><AuditStamp id={row.auditId} date={row.startedAt} /></td>
            <td>{row.pagesAudited}</td>
            <td><div>
              <strong class={['overview-result', { uncertain: !!note }]} title={note || null}>
                {#if validation}{t('Scoped')}{:else}<Score audit={row} value={row.overallScore} />{/if}
              </strong>
              {#if !validation}<small class="overview-origin muted">{scoringModelLabel(row.scoringVersion)}</small>{/if}
            </div></td>
          </tr>
        {/each}
      </DataTable>
    </div>
  </section>
{/if}
