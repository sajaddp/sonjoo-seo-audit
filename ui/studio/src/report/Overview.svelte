<script lang="ts">
  import ScoreRing from '../start/ScoreRing.svelte';
  import { t, language } from '../../../workbench/locale.js';

  type Metric = { name: string; value: number | null; href?: string; detail?: string };
  let { score, minimum, insufficient, metrics }: {
    score: number | string | null;
    minimum: boolean;
    insufficient: boolean;
    metrics: Metric[];
  } = $props();

  const numbers = new Intl.NumberFormat(language ?? undefined);
</script>

<div class="report-score-main flex items-center gap-3">
  {#if score != null}
    <div class="report-score">
      <ScoreRing {score} {minimum} />
      {#if !minimum}
        <meter class="sr-only" min="0" max="100" value={Number(score)} aria-label={t('Audit score')}></meter>
      {/if}
    </div>
    <strong>{t(minimum ? 'Minimum audit score' : 'Audit score')}</strong>
  {:else}
    <div>
      <span class="muted">{t('Audit score')}</span>
      <strong class="score-state block">{t(insufficient ? 'Insufficient evidence' : 'No score')}</strong>
    </div>
  {/if}
</div>
<dl class="report-metrics">
  {#each metrics as metric}
    <div>
      <dt>{metric.name}</dt>
      <dd>
        {#if metric.href && metric.value}
          <a href={metric.href} aria-label={t('Review {count} {label}', {
            count: numbers.format(metric.value), label: metric.name.toLocaleLowerCase(language)
          })}>{numbers.format(metric.value)}</a>
        {:else}
          {metric.value == null ? '—' : numbers.format(metric.value)}
        {/if}
        {#if metric.detail}<small>{metric.detail}</small>{/if}
      </dd>
    </div>
  {/each}
</dl>
