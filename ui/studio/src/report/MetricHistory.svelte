<script>
  import { language, t } from '../../../workbench/locale.js';
  import { reportHref } from '../../../workbench/core.js';
  import { metricSeries } from '../../../workbench/history-metrics.js';

  let { history, metric } = $props();
  const dates = new Intl.DateTimeFormat(language, { calendar:'gregory', dateStyle:'medium', timeStyle:'medium' });
  const labels = {
    checked: ['Checked URL history', 'Pages checked out of attempted URLs. The measured inventory can also include redirect destinations.'],
    http: ['HTTP errors', 'Initial 4xx and 5xx responses out of inventory URLs with a recorded response.'],
    indexability: ['Indexable URLs', 'URLs marked indexable out of all inventory URLs.'],
  };
  const reasons = { limited:'Incomplete', incompatible:'Not comparable', missing:'Unavailable' };
  const points = $derived(metricSeries(history,metric));
  const latest = $derived(points.at(-1));
  const observed = $derived(points.filter(row => row.observed));
  const max = $derived(Math.max(1,...observed.map(p => p.value)));
  const x = i => 4 + 104*i/(points.length-1);
  const y = n => 26 - 22*n/max;
  const signed = n => (n>0?'+':'')+n;
</script>

{#if latest && (points.length > 1 || (metric !== 'checked' && latest.value != null))}
  <details class="metric-history report-disclosure">
    <summary>
      <span>{t(labels[metric][0])}</span>
      {#if metric !== 'checked'}<strong>{latest.value ?? t('Unavailable')}</strong>{/if}
      {#if observed.length >= 2}
        <svg viewBox="0 0 112 30" width="112" height="30" aria-hidden="true">
          {#each points as p,i}
            {#if p.observed}
              {#if points[i-1]?.observed}
                <line x1={x(i-1)} x2={x(i)} y1={y(points[i-1].value)} y2={y(p.value)} stroke="currentColor" stroke-width="1.75"/>
              {/if}
              <circle cx={x(i)} cy={y(p.value)} r="2.5" fill="currentColor"/>
            {/if}
          {/each}
        </svg>
        {#if latest.delta != null}<bdi dir="ltr">{signed(latest.delta)}</bdi>{/if}
      {/if}
    </summary>
    <p class="muted">{t(labels[metric][1])} {t('Up to 10 saved audits. Gaps indicate missing or incompatible measurements. Changes are counts, not confirmed fixes.')}</p>
    <ol>
      {#each points as p}
        {const report = $derived(reportHref(p.auditId))}
        {const date = $derived(Number.isFinite(Date.parse(p.date)) ? dates.format(new Date(p.date)) : p.auditId)}
        <li>
          <a href={report} target="_blank" rel="noopener"><time datetime={p.date}>{date}</time><span class="sr-only"> · {p.auditId}</span></a>
          <span>
            <bdi dir="ltr">{p.value ?? '—'}{#if p.value != null && p.total != null} / {p.total}{/if}</bdi>
            {#if p.delta != null} · {t('Change')} <bdi dir="ltr">{signed(p.delta)}</bdi>{/if}
            {#if !p.observed} · {t(reasons[p.state] ?? 'Not measured')}{/if}
          </span>
          {#if p.value != null && p.statusClass && metric === 'checked'}
            <a href={report+'#crawl-explorer?measurement=measured'} target="_blank" rel="noopener">{t('Measured URLs')}<span class="sr-only"> · {date} · {p.auditId}</span></a>
          {:else if p.value != null && metric === 'indexability'}
            <a href={report+'#crawl-explorer?indexability=indexable'} target="_blank" rel="noopener">{t('Indexable')}<span class="sr-only"> · {date} · {p.auditId}</span></a>
          {:else if p.value != null && metric === 'http'}
            <span>{#each ['4xx','5xx'] as code}
              <a href={report+'#crawl-explorer?statusClass='+code} target="_blank" rel="noopener"><bdi dir="ltr">{code} ({p.statusClass[code] ?? 0})</bdi><span class="sr-only"> · {date} · {p.auditId}</span></a>
            {/each}</span>
          {/if}
        </li>
      {/each}
    </ol>
  </details>
{/if}
<style>
  .metric-history { grid-column:1/-1; font-variant-numeric:tabular-nums; }
  .metric-history summary { display:flex; flex-wrap:wrap; align-items:center; gap:8px; }
  svg { color:var(--accent); max-width:32%; }
  ol { container-type:inline-size; padding:0; margin:0; list-style:none; }
  li { border-top:1px solid var(--line); display:grid; grid-template-columns:1fr 1fr 8rem; align-items:baseline; gap:4px 10px; padding-block:8px; }
  li > span { display:flex; gap:6px; flex-wrap:wrap; }
  li > :nth-child(3) { justify-self:end; }
  @container (max-width: 32rem) {
    li { grid-template-columns:1fr auto; }
    li > :nth-child(2) { grid-row:2; grid-column:1/-1; }
  }
  @container (max-width: 20rem) {
    li { grid-template-columns:1fr; }
    li > :nth-child(3) { justify-self:start; }
  }
</style>
