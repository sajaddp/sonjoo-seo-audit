<script>
  import { t, isolateLtr } from '../../../workbench/locale.js';
  import { safeAddress, counted, formatDate, reportHref } from '../../../workbench/core.js';
  import { profileHref } from '../../../workbench/profiles.js';
  import { pathFor, websiteOrigin, cadence } from '../../../workbench/library.js';
  import SiteMark from '../SiteMark.svelte';

  let { site, schedules } = $props();
  const { domain, latest, auditCount, scoringModelChanged } = $derived(site);
  const target = $derived(safeAddress(latest?.startUrl));
  const report = $derived(latest?.auditId && reportHref(latest.auditId));
  const origin = $derived(websiteOrigin(target));
  const scheduled = $derived(schedules?.get(origin));
  const state = $derived(cadence(scheduled));
  const label = action => t('{action} for {url}', { action, url:isolateLtr(domain) });
</script>

{#snippet comparison()}
  {#if report && auditCount > 1}
    <a class="lib-subtle-link" href={report+'#audit-comparison'}>{t(scoringModelChanged ? 'Scoring model changed' : 'Compare audits')}</a>
  {:else}<span class="muted">{t('No comparison')}</span>{/if}
{/snippet}
{#snippet monitor()}
  {#if schedules}
    <a class="lib-state-link" href={pathFor('/schedules',{domain})} aria-label={t('{state}, monitoring for {domain}.',{state:state.label,domain:isolateLtr(domain)})}>
      <span class="pill lib-pill" data-tone={state.tone}>{state.label}</span>
    </a>
  {:else}—{/if}
{/snippet}
{#snippet audit()}
  {#if target}<a href={pathFor('/run',{url:String(target)})} class="button lib-small-button" aria-label={label(t('New audit'))}>{t('New audit')}</a>{:else}—{/if}
{/snippet}
<tr>
  <td class="lib-primary-cell"><div class="lib-identity">
    <SiteMark value={domain}/>
    <div><a class="lib-strong-link" href={pathFor('/sites',{domain})}>{domain}</a>
      <div class="lib-meta">{t('Last audited ')}<time datetime={latest?.startedAt}>{formatDate(latest?.startedAt)}</time></div>
      {#if target}<a href={profileHref(target)} class="lib-subtle-link" aria-label={label(t('Crawl profiles'))}>{t('Crawl profiles')}</a>{/if}
      <div class="lib-site-compact"><small class="lib-meta">{counted(auditCount,'report')}</small>{@render monitor()}{@render audit()}</div>
    </div>
  </div></td>
  <td>
    {#if report}
      <a href={report} class="lib-number">
        {latest.failedCount == null ? '—' : counted(latest.failedCount,'failure')}
        <span class="sr-only">, {t('latest report for {domain}',{domain:isolateLtr(domain)})}</span>
      </a>
      <span class="lib-meta">{latest.warningCount == null ? '—' : counted(latest.warningCount,'warning')}</span>
    {:else}—{/if}
    <div class="lib-site-compact">{@render comparison()}</div>
  </td>
  <td>{@render comparison()}</td>
  <td><a href={pathFor('/history',{domain})} class="lib-number" aria-label={label(counted(auditCount,'audit'))}>{auditCount}</a></td>
  <td>{@render monitor()}{#if target}<small class="lib-meta">{origin}</small>{/if}</td>
  <td class="lib-end">{@render audit()}</td>
</tr>
