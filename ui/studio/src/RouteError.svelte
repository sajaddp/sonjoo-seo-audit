<script>
  import { t } from '../../workbench/locale.js';
  let { error, retry, retained } = $props();
  const missing = $derived(error.status === 404);
  const message = $derived(retry && missing
    ? retained ? t('Temporary reports expire after 15 minutes or when another audit starts. Open Reports to find saved audits.')
      : t('This report is missing or has been removed from Reports.')
    : error.message ?? t('The report could not be opened.'));
  const title = $derived(t(retry ? 'Report unavailable' : 'Could not open this page'));
</script>

<svelte:head><title>{title} · Sonjoo</title></svelte:head>
<header class="page-header">
  <div class="page-heading">
    <h1>{title}</h1>
    <p class="page-description" role="alert">{message}</p>
  </div>
  <div class="page-actions">
    {#if retry}
      <div class="row">
        <a href="/history" class="button primary">{t('Open saved reports')}</a>
        {#if missing}<a href="/run" class="button">{t('New audit')}</a>
        {:else}<button type="button" class="button" onclick={retry}>{t('Retry')}</button>{/if}
      </div>
    {:else}
      <a class="button" href={location.href}>{t('Try again')}</a>
    {/if}
  </div>
</header>
