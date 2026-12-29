<script>
  import { isolateLtr, t } from '../../../workbench/locale.js';
  import { api, counted, reportHref, scoringModelLabel } from '../../../workbench/core.js';
  import Replay from '../start/Replay.svelte';
  import Trend from './Trend.svelte';
  import AuditStamp from './AuditStamp.svelte';
  let replay = $state('');
  import { PAGE_SIZE, pathFor } from '../../../workbench/library.js';
  import Table from './Table.svelte';
  import Score from './Score.svelte';
  import Icon from '../Icon.svelte';
  import DomainFilter from './DomainFilter.svelte';

  const sources = { cli:'CLI',dashboard:t('Dashboard'),schedule:t('Scheduled'),mcp:'MCP',validation:t('Fix validation') };
  const params = new URLSearchParams(location.search);
  const domain = params.get('domain') || '';
  const number = Number(params.get('page'));
  const page = Number.isSafeInteger(number) && number >= 1 && number <= 40000 ? number : 1;
  const offset = (page - 1) * PAGE_SIZE;
  const historyUrl = n => pathFor('/history',{domain,page:n>1?n:''});
  let range = $state('');
  async function load() {
    range = '';
    const data = await api(pathFor('/api/audits',{domain,limit:PAGE_SIZE+1,offset:String(offset)}));
    const shown = data.slice(0,PAGE_SIZE);
    if (shown.length) range = t('Showing {range}', {range:isolateLtr((offset+1)+'–'+(offset+shown.length))});
    return { next:data.length>PAGE_SIZE, rows:shown.map(row => ({
      ...row,
      pages:Number.isFinite(row.pagesAudited) ? counted(row.pagesAudited,'page') : t('Unknown page count'),
      failures:row.failedCount == null ? t('Failures unknown') : counted(row.failedCount,'failure'),
      warnings:row.warningCount == null ? t('Warnings unknown') : counted(row.warningCount,'warning'),
      sourceLabel:sources[row.source] || row.source || t('Unknown'),
      href:reportHref(row.auditId) + (row.source === 'validation' ? '#fix-validation' : '')
    })) };
  }
  let pending = $state.raw(load());
</script>

<header class="page-header">
  <div class="page-heading"><h1>{t('Reports')}</h1>
    <p class="page-description">{domain ? t('Saved reports and score history for {domain}.',{domain:isolateLtr(domain)}) : t('Find saved audits and follow how results change over time.')}</p>
  </div>
  <div class="page-actions"><a class="button primary" href="/run">{t('New audit')}</a></div>
</header>
{#if domain}
  <section class="panel lib-panel lib-trend" aria-labelledby="history-trend-title">
    <div class="lib-panel-head"><h2 id="history-trend-title">{t('Score history')}</h2>
      <a href="/history" class="lib-subtle-link">{t('All audit reports')}</a>
    </div>
    <Trend {domain} />
  </section>
{/if}
<section class="panel lib-panel" aria-labelledby="saved-audits-title">
  <div class="lib-panel-head"><h2 id="saved-audits-title">{t('Saved audits')}</h2>
    <p class="lib-results-count muted" role="status">{range}</p>
  </div>
  <DomainFilter {domain}/>
  {#await pending}
    <p class="lib-state muted" role="status" aria-busy="true">{t('Loading saved audits…')}</p>
  {:then data}
    {#if !data.rows.length}
      <div class="empty-state">
        <h2>{t(page > 1 ? 'No audits on this page' : domain ? 'No saved audits for this domain' : 'No saved audits yet')}</h2>
        <p>{t(page > 1 ? 'Audit counts may change as reports are added or removed.' : 'Save an audit to return to its findings later.')}</p>
        <a href={page>1 ? historyUrl(1) : '/run'} class="button primary">{t(page>1 ? 'Back to first page':'Start an audit')}</a>
      </div>
    {:else}
      <Table title={t('Saved audits')} type="lib-archive-table" headings={[[ 'Audit URL','lib-primary-cell'],['Date and time'],['Score'],['Pages'],['Scored checks'],['Source']]}>
        {#each data.rows as row (row.auditId)}
          <tr>
            <td class="lib-primary-cell"><div class="lib-identity lib-report-identity">
              <span class="lib-site-icon" aria-hidden="true"><Icon name="reports" size={17}/></span>
              <div><a href={row.href} class="lib-strong-link"><bdi dir="ltr">{row.startUrl || row.domain || row.auditId}</bdi></a>
                {#if row.hasCaptures}<button type="button" onclick={() => replay = '/api'+reportHref(row.auditId)+'/captures'}>{t('Replay crawl')}</button>{/if}
                {#if row.projectName && row.projectName!=='default'}<div class="lib-meta">{row.projectName}</div>{/if}
                <div class="lib-meta lib-archive-compact">{row.pages} · {row.sourceLabel}
                  <div>{t('Scored checks')} · {row.failures}, {row.warnings}</div>
                </div>
              </div>
            </div></td>
            <td><AuditStamp id={row.auditId} date={row.startedAt} /></td>
            <td>
              {#if row.source === 'validation'}<span class="muted" title={t('The result covers the selected checks.')}>{t('Scoped')}</span>
              {:else}<Score audit={row} value={row.overallScore}/><span class="lib-meta">{scoringModelLabel(row.scoringVersion)}</span>{/if}
            </td>
            <td><span class="lib-number">{Number.isFinite(row.pagesAudited) ? row.pagesAudited : '—'}</span></td>
            <td><div class="lib-rule-counts">
              <span class="pill lib-pill" data-tone={row.failedCount?'negative':'neutral'}>{row.failures}</span>
              <span class="pill lib-pill" data-tone={row.warningCount?'warning':'neutral'}>{row.warnings}</span>
            </div></td>
            <td><span class="pill lib-pill" data-tone={row.source==='schedule'?'positive':'neutral'}>{row.sourceLabel}</span></td>
          </tr>
        {/each}
      </Table>
      <p class="muted lib-archive-note">{t('Counts cover scored checks across pages. Open a report to see diagnostic checks as well.')}</p>
      {#if page>1 || data.next}
        <nav class="lib-pagination" aria-label={t('Audit pages')}><span class="muted">{t('Page')} {page}</span><div class="row">
          {#if page>1}<a class="button lib-small-button" href={historyUrl(page-1)}>{t('Previous page')}</a>{/if}
          {#if data.next}<a class="button lib-small-button" href={historyUrl(page+1)}>{t('Next page')}</a>{/if}
        </div></nav>
      {/if}
    {/if}
  {:catch error}
    <div class="lib-state lib-state-error"><p role="alert">{t('Could not load saved audits.')} {error.message}</p><button onclick={() => pending=load()}>{t('Try again')}</button></div>
  {/await}
</section>
{#if replay}<Replay endpoint={replay} close={() => replay = ''} />{/if}
