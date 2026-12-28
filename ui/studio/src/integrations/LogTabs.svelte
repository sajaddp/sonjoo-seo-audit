<script>
  import Icon from '../Icon.svelte';
  import { t } from '../../../workbench/locale.js';

  let { project, label, views, busy, show } = $props();
  const symbols = ['summary', 'search', 'scope-list', 'code', 'scope-crawl', 'clock', 'activity', 'compare', 'download'];
</script>

<div role="group" aria-label={t('Log views')}>
  <nav class="context-nav log-tabs" data-heading={t('Log analysis')} aria-label={t('Log analysis')} hidden={!project} inert={busy}>
    {#each views as view, index}
      <button type="button" value={view} title={t(view)} aria-pressed={label === view} onclick={() => show(view)}>
        <Icon name={symbols[index]} size={17}/><span>{t(view)}</span>
      </button>
    {/each}
  </nav>
</div>
