<script>
  import { t, isolateLtr } from '../../../workbench/locale.js';
  import { safeAddress, counted, formatDate, scoringModelLabel, reportHref } from '../../../workbench/core.js';
  import { profileHref } from '../../../workbench/profiles.js';
  import { pathFor, websiteOrigin, pointChange, cadence } from '../../../workbench/library.js';
  import SiteMark from '../SiteMark.svelte';
  import Score from './Score.svelte';

  let { site, schedules } = $props();
  const { domain, latest, auditCount, scoreDelta, scoringModelChanged, sparkline } = $derived(site);
  const target = $derived(safeAddress(latest?.startUrl));
  const report = $derived(latest?.auditId && reportHref(latest.auditId));
  const origin = $derived(websiteOrigin(target));
  const scheduled = $derived(schedules?.get(origin));
  const state = $derived(cadence(scheduled));
  const change = $derived(pointChange(scoreDelta));
  const label = action => t('{action} for {url}', { action, url:isolateLtr(domain) });
</script>

{#snippet delta()}
  {#if report && scoringModelChanged}
    <a class="lib-subtle-link" href={report+'#audit-comparison'}>{t('Scoring model changed')}</a>
  {:else if report && Number.isFinite(scoreDelta)}
    <a class="lib-subtle-link" href={report+'#audit-comparison'} aria-label={t('{change}. Compare audit scope for {domain}.', {change,domain:isolateLtr(domain)})}>{change}</a>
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
  <td class="lib-nowrap">
    {#if report}
      <a href={report} class="lib-score-link"><Score audit={latest} value={latest.overallScore}/><span class="sr-only">, {t('latest report for {domain}',{domain:isolateLtr(domain)})}</span></a>
    {:else}—{/if}
    {#if latest}<span class="lib-meta">{scoringModelLabel(latest.scoringVersion)}</span>{/if}
    <div class="lib-site-compact lib-site-difference">{@render delta()}</div>
  </td>
  <td>{@render delta()}
    {#if Array.isArray(sparkline) && sparkline.length > 1 && sparkline.every(Number.isFinite)}
      <svg viewBox="0 0 92 30" class="site-trend" role="img" aria-label={t('Recent scores, oldest first: {scores}',{scores:isolateLtr(sparkline.join(', '))})}>
        <polyline points={sparkline.map((value,i)=>(1+90*i/(sparkline.length-1))+','+(29-value*.28)).join(' ')}/>
      </svg>
    {/if}
  </td>
  <td><a href={pathFor('/history',{domain})} class="lib-number" aria-label={label(counted(auditCount,'audit'))}>{auditCount}</a></td>
  <td>{@render monitor()}{#if target}<small class="lib-meta">{origin}</small>{/if}</td>
  <td class="lib-end">{@render audit()}</td>
</tr>
