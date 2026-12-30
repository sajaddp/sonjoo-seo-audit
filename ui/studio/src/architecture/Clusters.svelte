<script>
  import { t } from '../../../workbench/locale.js';
  import { quantity } from './model.js';
  let { data, cluster, drill, loading, visible } = $props();
  const total = $derived(data.clusters.reduce((sum, item) => sum + item.count, 0));
</script>

<section aria-label={t('Site overview')} aria-busy={loading}>
  <strong>{t('{total} URLs in crawl · {count} in groups · {visible} on map', {
    total: quantity(data.summary.urls), count: quantity(total), visible: quantity(visible)
  })}</strong>
  <p class="muted">{t('Select a first path segment to zoom in. Only links between visible URLs are drawn.')}</p>
  <div class="clusters">
    {#each data.clusters as item, i}
      <button type="button" aria-pressed={cluster === i} aria-disabled={loading} onclick={() => !loading && drill(i)}>
        <bdi>{item.section ?? t('Other paths')}</bdi>
        <span aria-hidden="true"><i style:width={100 * item.count / total + '%'}></i></span>
        <strong>{quantity(item.count)}</strong>
        {#if data.coverage.graphAvailable}
          <small>
            {t('Max. link distance')} {quantity(item.maxDistance)}
            {#if item.noPath} · {t('No observed path')} {quantity(item.noPath)}{/if}
            {#if item.unknown} · {t('Unknown')} {quantity(item.unknown)}{/if}
          </small>
        {/if}
      </button>
    {/each}
  </div>
</section>
<style>
  section { padding-block: 10px; font-size: .88rem; border-block: 1px solid var(--line); }
  .clusters { display: grid; max-height: 16rem; overflow: auto; padding: 4px; }
  button { display: grid; grid-template-columns: minmax(0, 1fr) 25% 5em minmax(0, 2fr); border-color: transparent; text-align: start; border-radius: 6px; font-variant-numeric: tabular-nums; }
  button[aria-pressed=true] { border-color: var(--ink); }
  bdi { overflow-wrap: anywhere; }
  small { font-size: .8rem; color: var(--muted); }
  span { height: 6px; background: var(--line); }
  i { display: block; min-width: 1px; height: 100%; background: var(--ink); }
  @container (max-width: 700px) {
    button { grid-template-columns: minmax(0, 1fr) 25% 4em; }
    small { grid-column: 1 / -1; }
  }
</style>
