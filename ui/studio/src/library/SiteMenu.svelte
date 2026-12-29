<script>
  import Icon from '../Icon.svelte';
  import { t } from '../../../workbench/locale.js';
  import { profileHref } from '../../../workbench/profiles.js';
  import { pathFor } from '../../../workbench/library.js';
  let { domain, active, origin } = $props();
  const links = $derived([
    [t('Overview'), 'overview', pathFor('/sites', { domain })],
    [t('Audit history'), 'reports', pathFor('/history', { domain })],
    [t('Schedules'), 'schedule', pathFor('/schedules', { domain })],
    [t('Crawl profiles'), 'settings', profileHref(origin || '')],
  ]);
</script>

<nav class="context-nav site-nav" aria-label={t('Site sections')} data-heading={t('Site')}>
  {#each links as [name, symbol, href]}
    <a {href} title={name} aria-current={active === name ? 'page' : undefined}><Icon name={symbol} size={17} />{name}</a>
  {/each}
</nav>
