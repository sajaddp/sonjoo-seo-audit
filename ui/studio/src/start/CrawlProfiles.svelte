<script>
  import { onMount, tick, untrack } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { getInfo } from '../../../workbench/core.js';
  import { normalizeWebsiteAddress, loadCrawlProfiles, profileScope, profileRendering } from '../../../workbench/profiles.js';
  import ProfileEditor from './ProfileEditor.svelte';

  let { initialUrl, onSite } = $props();
  let input;
  let heading = $state();
  let url = $state(untrack(() => initialUrl));
  let site = $state('');
  let profiles = $state.raw([]);
  let defaults = $state.raw(null);
  let busy = $state(false);
  let status = $state('');
  let error = $state('');
  let editing = $state(false);
  let profile = $state.raw(null);
  let serial = 0;
  const scopes = { list: t('URL list'), single: t('Single page'), crawl: t('Website crawl') };

  async function load(value, focus, saved = false) {
    const selected = normalizeWebsiteAddress(value);
    if (!selected) {
      error = 'Enter an HTTP or HTTPS website URL.';
      input.focus();
      return;
    }
    const token = ++serial;
    busy = true;
    error = '';
    status = saved ? 'Crawl profile saved.' : 'Loading crawl profiles…';
    try {
      defaults ??= (await getInfo()).auditDefaults;
      const records = await loadCrawlProfiles(selected);
      if (token !== serial) return;
      site = selected;
      onSite(site);
      profiles = records;
      if (!saved) status = '';
      editing = false;
      if (focus) await focusHeading();
    } catch (failure) {
      if (token !== serial) return;
      status = '';
      error = failure.message;
    } finally { if (token === serial) busy = false; }
  }

  async function focusHeading() {
    await tick();
    heading?.focus();
  }

  function edit(row) {
    profile = row;
    editing = true;
    status = '';
    focusHeading();
  }

  onMount(() => {
    if (initialUrl) load(initialUrl, location.hash === '#crawl-profiles');
  });
</script>

<h2 id="crawl-profiles-title">{t('Crawl profiles')}</h2>
<form class="profile-site-picker" onsubmit={event => { event.preventDefault(); load(url, true); }}>
  <label class="field profile-field"><span class="label">{t('Website for profiles')}</span>
    <input type="text" inputmode="url" autocomplete="url" spellcheck="false" required maxlength="2048"
      placeholder="https://example.com" bind:this={input} bind:value={url} />
  </label>
  <button type="submit" class="button" disabled={busy}>{t('Show profiles')}</button>
</form>
<p class="profile-status muted" role="status">{status}</p>
<p class="profile-status profile-error" role="alert">{error}</p>
<div class="profile-content" aria-busy={busy || undefined}>
  {#if editing}
    <ProfileEditor {site} {profile} {defaults} bind:heading onSave={() => load(site, true, true)}
      onCancel={() => { editing = false; focusHeading(); }} />
  {:else if site}
    <div class="profile-list-head">
      <h3 tabindex="-1" bind:this={heading}>{new URL(site).origin}</h3>
      <button type="button" class="button primary" onclick={() => edit(null)}>{t('New crawl profile')}</button>
    </div>
    {#if profiles.length}
      <ul class="profile-list">
        {#each profiles as item (item.id)}
          {const count = $derived(item.config?.custom?.extract?.length ?? 0)}
          <li class="profile-list-row">
            <div>
              <strong><bdi>{item.name}</bdi></strong>
              {#if item.isDefault}<span class="pill ok profile-default">{t('Site default')}</span>{/if}
              <p class="muted"><bdi>{item.url}</bdi></p>
            </div>
            <div>{scopes[profileScope(item.options)]}
              <p class="muted">{profileRendering(item.options, defaults.measureCwv) ? 'Chromium' : t('HTTP responses')}
                {#if count} · {count} {t('extraction')} {count === 1 ? 'rule' : 'rules'}{/if}
              </p>
            </div>
            <div class="row profile-actions">
              <button type="button" class="button" aria-label={'Edit ' + item.name} onclick={() => edit(item)}>{t('Edit')}</button>
              <a class="button" href={'/run?' + new URLSearchParams({ url: item.url, profileId: item.id })}
                aria-label={'Use profile ' + item.name + ' for a new audit'}>{t('Use profile')}</a>
            </div>
          </li>
        {/each}
      </ul>
    {:else}<p class="muted">{t('No crawl profiles saved for this site.')}</p>{/if}
  {/if}
</div>
