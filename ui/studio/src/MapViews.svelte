<script lang="ts">
  import { t } from '../../workbench/locale.js';

  let { onchange, active, recorded, network, force }: {
    onchange: (mode: string) => void;
    active: string;
    recorded: boolean;
    network: boolean;
    force: boolean;
  } = $props();
  const groups = $derived([
    { name: t('Internal links'), views: [
      ['hierarchy', t(recorded ? 'Recorded crawl depth' : 'Link distance')],
      ['network', t('Link network')], ['force', t('Force diagram')]
    ] },
    { name: t('Crawl structure'), views: [['crawl', t('Crawl tree')], ['radial', t('Radial crawl')]] },
    { name: t('Directories'), views: [
      ['directory', t('Directory tree')], ['directory-map', t('Directory map')], ['sunburst', t('Sunburst')]
    ] }
  ]);
</script>

<div class="architecture-mode row" role="group" aria-label={t('View by')}>
  <button type="button" aria-pressed={active === 'overview'} onclick={() => onchange('overview')}>{t('Site overview')}</button>
  {#each groups as group}
    {const current = $derived(group.views.some(([mode]) => mode === active))}
    <select aria-label={group.name} class={{ current }} value={current ? active : ''} onchange={event => onchange(event.currentTarget.value)}>
      <option disabled value="">{group.name}</option>
      {#each group.views as [mode, label]}
        <option value={mode} disabled={(mode === 'network' && !network) || (mode === 'force' && !force)}>{label}</option>
      {/each}
    </select>
  {/each}
</div>

<style>
  .architecture-mode { padding-block-start: 8px; }
  .architecture-mode :is(button, select) { width: auto; max-width: 100%; font-size: .85rem; font-weight: 500; }
  .architecture-mode :is(button[aria-pressed=true], .current) { color: var(--ink); background-color: var(--accent-soft); border-color: var(--ink); }
</style>
