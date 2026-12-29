<script lang="ts">
  import { t, language } from '../../../workbench/locale.js';

  type Metric = { name: string; value: number | null; href?: string; detail?: string };
  let { health, partial, metrics }: { health: string; partial: boolean; metrics: Metric[] } = $props();

  const numbers = new Intl.NumberFormat(language ?? undefined);
</script>

<div class="report-health" data-health={health}>
  <span class="muted">{t('Audit health')}</span>
  <strong class="block">{t(health)}</strong>
  {#if partial && health !== 'Insufficient data'}
    <small class="muted">{t('Based on partial measurements')}</small>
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
