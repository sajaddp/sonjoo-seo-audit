<script>
  import { formatDate } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  let { points } = $props();
  const first = $derived(Date.parse(points[0].date));
  const duration = $derived(Date.parse(points.at(-1).date) - first);
  const coordinates = $derived(points.map((point,index) => ({
    x: points.length===1 ? 320 : 7 + (duration>0 ? (Date.parse(point.date)-first)/duration : index/(points.length-1))*626,
    y: 138 - Math.min(100,Math.max(0,point.score))*1.24,
    caption: t('{date} · {score} / 100',{date:formatDate(point.date),score:point.score}),
  })));
</script>
<div class="lib-history-plot">
  <div class="lib-chart-axes" dir="ltr">
    <div class="lib-chart-labels" aria-hidden="true"><span>100</span><span>50</span><span>0</span></div>
    <svg viewBox="0 0 640 160" role="img" preserveAspectRatio="none"
      aria-label={t('Audit score over time on a scale from 0 to 100. {points}',{points:coordinates.map(c=>c.caption).join(' · ')})}>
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
  {#if points.length>1}<p class="muted lib-meta">{t('Each point is a saved audit. Check scope and measurement settings before comparing scores.')}</p>{/if}
</div>
