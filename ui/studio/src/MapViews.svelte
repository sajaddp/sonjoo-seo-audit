<script lang="ts">
  import { t } from '../../workbench/locale.js';

  let { onchange }: { onchange: (mode: string) => void } = $props();
  let active = $state('hierarchy');
  let recorded = $state(false);
  let network = $state(false);
  let force = $state(false);
  const views = $derived([
    ['hierarchy', t(recorded ? 'Recorded crawl depth' : 'Link distance')],
    ['network', t('Link network')], ['crawl', t('Crawl tree')], ['radial', t('Radial crawl')],
    ['directory', t('Directory tree')], ['sunburst', t('Sunburst')], ['force', t('Force diagram')]
  ]);

  export function select(mode: string) {
    if (!views.some(([key]) => key === mode)) return false;
    active = mode;
    return true;
  }
  export function coverage(hasGraph: boolean, hasNodes: boolean, hasDistance: boolean) {
    network = hasGraph && hasNodes;
    force = hasGraph;
    recorded = !hasDistance;
    return views[0][1];
  }
</script>

<div class="architecture-mode flex flex-wrap items-center gap-1" role="group" aria-label={t('View by')}>
  {#each views as [mode, label]}
    <button type="button" aria-pressed={active === mode} onclick={() => onchange(mode)}
      disabled={(mode === 'network' && !network) || (mode === 'force' && !force)}>{label}</button>
  {/each}
</div>

<style>
  .architecture-mode { padding-block-start: 8px; }
  .architecture-mode button {
    border-color: transparent;
    background: transparent;
    font-weight: 500;
    padding-inline: 10px;
    font-size: .85rem;
    color: var(--muted);
  }
  .architecture-mode button[aria-pressed=true] {
    background: var(--ink);
    color: var(--surface);
  }
</style>
