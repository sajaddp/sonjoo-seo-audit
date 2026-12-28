<script>
  import { counted } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { counts, counting, evidenceSources } from '../../../workbench/logs.js';
  import DataTable from './DataTable.svelte';
  import LogScope from './LogScope.svelte';

  let { data, query, children } = $props();
  const info = $derived(data.overview);
  const traffic = $derived(data.aiTraffic);
  const check = $derived(data.observation);
  const active = $derived([query.bot, query.client, query.identity, query.status && 'HTTP ' + query.status,
    query.outcome, query.source && t('File') + ' ' + query.source, query.url, query.variant,
    query.from && t('From') + ' ' + query.from, query.until && t('Until (exclusive)') + ' ' + query.until,
    query.botsOnly && t('Recognized crawlers only'), query.verify && t('Online verification enabled'),
    query.reveal && t('Private details visible'), query.requestsFor].filter(Boolean));
  const totals = $derived([
    [data.matched === 1 ? 'Matching event' : 'Matching events', data.matched],
    ['Crawler claims', info.botEvents], ['Distinct URLs', info.distinctUrls], ['Paths', info.distinctPaths],
  ]);
</script>

{#if active.length}<p class="log-active">{active.join(' · ')}</p>{/if}
<div class="log-summary" role="status">
  <dl>{#each totals as [label, count]}<div><dt>{t(label)}</dt><dd>{count?.toLocaleString() ?? t('Unknown')}</dd></div>{/each}</dl>
  <span>{counted(data.matchingGroups, 'matching row')} · {data.zone}
    {#if info.events > 0} · {info.localFirst.replace('T', ' ')} — {info.localLast.replace('T', ' ')}{/if}
  </span>
  {#if data.group === 'country' || query.field === 'country'}
    <span>{t('Local country estimates ·')} {data.countries.vintage ?? t('Database missing')}{data.countries.available ? '' : ' · ' + t('Unavailable')} {t('· Country cannot prove identity.')}</span>
  {/if}
  <LogScope provenance={data.provenance}/>
  {#if data.group === 'agent'}
    <p>{t('Show private details to review product names. Add a reviewed name to logs/crawlers.json in Sonjoo home, then run this report again.')}</p>
  {/if}
  <span>{counted(info.observedDays, 'observed day')} · {counted(info.daysWithoutObservations, 'day')} {t('without matching records. Log coverage may be incomplete.')}</span>
</div>

{@render children()}

{#if traffic}
  <section>
    <h3>{t('AI traffic by provider')}</h3>
    <p>{t('Independent requests in this selection. Crawler claims and referrals do not prove visits by unique people, rankings or citations.')}</p>
    {#if traffic.providers.Gemini || traffic.providers.Copilot}
      <p>{t('GoogleOther and Google-CloudVertexBot count as Google activity, bingbot as Microsoft activity. A request cannot prove use by Gemini or Copilot.')}</p>
    {/if}
    {#if traffic.filteredImport}<p>{t('A crawler filter was applied at import. Referral coverage is incomplete.')}</p>{/if}
    {#if Object.keys(traffic.providers).length}
      <DataTable label={t('AI traffic by provider')} tableClass="log-providers" columns={['Provider', 'Crawler requests', 'Observed referrals', 'Requests per referral'].map(label => t(label))}>
        {#each Object.entries(traffic.providers) as [name, p]}
          <tr><th scope="row">{name}</th><td>{p.crawlers}</td><td>{p.referrals}</td><td>{p.requestsPerReferral?.toFixed(2) ?? '—'}</td></tr>
        {/each}
      </DataTable>
    {:else}<p>{t('No matching provider signals.')}</p>{/if}
    <p>{t('Referer not collected ·')} {traffic.notCollected} {t('/ Empty ·')} {traffic.missing} {t('/ Ambiguous ·')} {traffic.ambiguous} {t('/ Missing agent ·')} {traffic.unknownAgent} {t('/ Excluded bot referrals ·')} {traffic.botReferrals}</p>
    <p class="muted">{t('A dash means no observed referrals, incomplete collection or a filter that can separate the two signals.')}</p>
  </section>
{/if}
<div class="row log-meta">
  <details open={!!check || info.firstMissingRanges.length > 0 || info.unknownVariants > 0}>
    <summary>{t('Coverage and verification details')}</summary>
    <p>{counting(data.provenance.counting)}</p>
    <p>{t('Import')} {data.importState} · {info.sources} {t('source files')}</p>
    {#if info.events > 0}<p>{counts(info.crawlers)}</p>{/if}
    <p>{t('A user agent is a claim. Range checks describe current IP ownership and cannot prove who made an earlier request.')}</p>
    {#if info.firstMissingRanges.length}
      <p class="muted">{t('First gaps (')}{data.zone}) · {info.firstMissingRanges.map(gap => gap.first === gap.last ? gap.first : gap.first + ' – ' + gap.last).join(', ')}</p>
    {/if}
    {#if info.unknownVariants > 0}<p>{t('Query information unavailable for')} {info.unknownVariants} {t('requests. Repeat and variant counts cover known URLs only.')}</p>{/if}
    {#if check}
      <p>{check.source} · {check.at} · HTTP {check.status} · {check.scope} {t('comparison ·')} {check.sameStatus} {t('same ·')} {check.differentStatus} {t('different')}{check.reportedNoindex ? ' · ' + t('noindex reported separately') : ''}</p>
    {/if}
    <p class="muted">{data.advisory}</p>
    <p class="muted">{t('Checked')} {data.verification.checkedAt}</p>
    {#each evidenceSources(data.verification) as source}<p class="muted">{source}</p>{/each}
  </details>
  {#if data.rows.some(row => row.events > 1)}<small class="muted">{t('Event bars compare groups on this page.')}</small>{/if}
</div>
