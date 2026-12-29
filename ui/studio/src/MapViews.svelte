<script lang="ts">
  import { t } from '../../workbench/locale.js';

  let { onchange, active, recorded, network, force }: {
    onchange: (mode: string) => void;
    active: string;
    recorded: boolean;
    network: boolean;
    force: boolean;
  } = $props();
  const views = $derived([
    ['overview', t('Site overview')], ['hierarchy', t(recorded ? 'Recorded crawl depth' : 'Link distance')],
    ['network', t('Link network')], ['crawl', t('Crawl tree')], ['radial', t('Radial crawl')],
    ['directory', t('Directory tree')], ['directory-map', t('Directory map')], ['sunburst', t('Sunburst')], ['force', t('Force diagram')]
  ]);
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
