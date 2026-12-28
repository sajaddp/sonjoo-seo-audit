<script>
  import { t } from '../../../workbench/locale.js';
  import { loadCrawlProfiles, profileLabel } from '../../../workbench/profiles.js';
  let { url, original = '', value = $bindable(), busy = $bindable(), disabled = false, children } = $props();
  let profiles = $state.raw([]);
  let error = $state('');
  const linked = profile => profile.options?.crawl === true && !profile.options.urlList;
  const unavailable = $derived(profiles.some(profile => profile.isDefault && !linked(profile)));
  const choices = $derived(profiles.filter(linked));
  let serial = 0;

  async function load() {
    const request = ++serial;
    profiles = [];
    error = '';
    value = original || 'default';
    busy = !!url;
    if (!url) return;
    try {
      const result = await loadCrawlProfiles(url);
      if (request !== serial) return;
      profiles = result;
      value = original || (unavailable ? 'frozen' : 'default');
    } catch (failure) {
      if (request !== serial) return;
      error = failure.message;
      value = original || 'frozen';
    } finally { if (request === serial) busy = false; }
  }

  $effect(() => { load(); });
</script>

<div class={original ? 'row' : undefined}>
  <label class="field lib-field"><span class="label">{t(original ? 'Crawl profile' : 'Crawl profile for scheduled runs')}</span>
    <select aria-label={t('Schedule crawl profile')} disabled={busy || disabled} bind:value>
      <option value="default" disabled={unavailable}>{t('Follow site default')}</option>
      <option value="frozen">{t('Keep saved audit settings')}</option>
      {#each choices as item}<option value={String(item.id)}>{profileLabel(item)}</option>{/each}
      {#if original && !['default','frozen'].includes(original) && !choices.some(item => String(item.id) === original)}
        <option value={original}>{t('Unavailable saved profile')}</option>
      {/if}
    </select>
  </label>
  {@render children?.()}
</div>
<p class={['muted', original ? 'lib-meta' : 'lib-form-notice']} role="status">
  {#if busy}{t('Loading linked crawl profiles…')}
  {:else if error}
    {t('Named profiles could not be loaded.')} {error}
    <button type="button" class="button lib-small-button" onclick={load}>{t('Retry profiles')}</button>
  {:else if url}
    {#if unavailable}{t('The current site default has a non-linked scope. Use saved audit settings or choose a linked crawl profile.')}
    {:else}{t('With no site default, the schedule uses saved audit settings. If a followed default changes to a non-linked scope, the scheduled run is recorded as failed.')}{/if}
  {/if}
</p>
