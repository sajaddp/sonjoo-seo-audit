<script>
  import { formatDate } from '../../../workbench/core.js';
  import { t, language } from '../../../workbench/locale.js';
  let { points } = $props();
  const first = $derived(Date.parse(points[0].date));
  const duration = $derived(Date.parse(points.at(-1).date) - first);
  const peak = $derived(2 * Math.max(1, Math.ceil(Math.max(...points.map(point => point.failedCount)) / 2)));
  const coordinates = $derived(points.map((point,index) => ({
    x: points.length===1 ? 320 : 7 + (duration>0 ? (Date.parse(point.date)-first)/duration : index/(points.length-1))*626,
    y: 138 - point.failedCount / peak * 124,
    caption: t('{date} · Failed checks: {count}', {date:formatDate(point.date),count:point.failedCount.toLocaleString(language)}),
  })));
</script>
<div class="lib-history-plot">
  <div class="lib-chart-axes" dir="ltr">
    <div class="lib-chart-labels" aria-hidden="true">{#each [peak,peak/2,0] as tick}<span>{tick.toLocaleString(language)}</span>{/each}</div>
    <svg viewBox="0 0 640 160" role="img" preserveAspectRatio="none"
      aria-label={t('Failed checks over time. {points}',{points:coordinates.map(c=>c.caption).join(' · ')})}>
      {#each [14,76,138] as y}<line x1="7" x2="633" y1={y} y2={y} class="lib-grid-line"/>{/each}
      {#if points.length>1}<polyline points={coordinates.map(({x,y})=>x+','+y).join(' ')} class="lib-chart-line"/>{/if}
      {#each coordinates as point}
        <circle cx={point.x} cy={point.y} r={points.length>40 ? 2 : 4} class="lib-chart-point"><title>{point.caption}</title></circle>
      {/each}
    </svg>
  </div>
  <div class="lib-chart-times" dir="ltr">
    <span dir="auto">{formatDate(points[0].date)}</span>
    {#if points.length>1}<span dir="auto">{formatDate(points.at(-1).date)}</span>{/if}
  </div>
  {#if points.length>1}<p class="muted lib-meta">{t('Each point is a saved audit. Check that the same pages and settings were used.')}</p>{/if}
</div>
