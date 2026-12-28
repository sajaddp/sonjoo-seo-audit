<script>
  import { t } from '../../../workbench/locale.js';
  import { siteMenu } from '../../../workbench/library.js';
  import CrawlProfiles from '../start/CrawlProfiles.svelte';

  let { initialUrl } = $props();
  function onSite(site) {
    const { hostname, origin } = new URL(site);
    siteMenu(hostname, t('Crawl profiles'), origin);
  }
</script>

<header class="page-header">
  <div class="page-heading"><h1>{t('Sites')}</h1></div>
  <div class="page-actions"><a class="button" href="/sites">{t('All sites')}</a></div>
</header>
<section class="profile-panel" id="crawl-profiles" aria-labelledby="crawl-profiles-title">
  <CrawlProfiles {initialUrl} {onSite} />
</section>
