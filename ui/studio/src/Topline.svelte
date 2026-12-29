<script>
  import { onMount } from 'svelte';
  import { api } from '../../workbench/core.js';
  import { subscribeRun } from '../../workbench/live.js';
  import { t } from '../../workbench/locale.js';
  import Icon from './Icon.svelte';
  import SiteMark from './SiteMark.svelte';

  let { title } = $props();
  let switcher, dialog, results, search, project, themeMenu, trigger;
  let request = 0;
  let run = $state.raw(null);
  let sites = $state.raw([]);
  let query = $state('');
  let state = $state('');
  let current = $state('');
  const siteHref = domain => '/sites?' + new URLSearchParams({domain});
  const matches = $derived(sites.filter(site => site.domain.toLowerCase().includes(query.trim().toLowerCase())));
  const themes = { system: 'system', light: 'sun', dark: 'moon' };
  let theme = $state(document.documentElement.dataset.theme || 'system');
  onMount(() => subscribeRun(value => { run = value; }));

  async function load() {
    const id = ++request;
    sites = [];
    state = 'loading';
    current = project.getAttribute('href');
    try {
      const data = await api('/api/domains');
      if (id !== request || !dialog.open) return;
      sites = data;
      state = 'loaded';
    } catch {
      if (id === request && dialog.open) state = 'error';
    }
  }

  function open() {
    query = '';
    dialog.showModal();
    search.focus();
    load();
  }

  function navigate(event) {
    if (event.isComposing) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      dialog.close();
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      results.querySelector('a')?.focus();
    } else if (event.key === 'Enter' && matches.length === 1) results.querySelector('a')?.click();
  }

  function apply(value, save = false) {
    theme = ['light', 'dark'].includes(value) ? value : 'system';
    const root = document.documentElement;
    if (theme === 'system') delete root.dataset.theme;
    else root.dataset.theme = theme;
    const settings = document.getElementById('settings-theme');
    if (settings) settings.value = theme;
    if (save) {
      try { localStorage.setItem('sonjoo-theme', theme); } catch { /* Applies to this page. */ }
    }
  }

  function dismiss() {
    themeMenu.open = false;
    trigger.focus();
  }
</script>

<svelte:window onstorage={e => { if (!e.key || e.key === 'sonjoo-theme') apply(e.newValue); }} />
<svelte:document
  onchange={e => { if (e.target.id === 'settings-theme') apply(e.target.value, true); }}
  onclick={e => { if (!themeMenu.contains(e.target)) themeMenu.open = false; }}
  onkeydown={e => { if (themeMenu.open && e.key === 'Escape') dismiss(); }} />

<button type="button" class="menu-button icon-button" aria-label={t('Open navigation')} aria-controls="sidebar" aria-expanded="false"><Icon name="menu" size={18}/></button>
<a class="mobile-wordmark" href="/" aria-label={t('Sonjoo workspace')}><span class="brand-mark"><img src="/workbench/sonjoo-whiteboard.png" alt="" width="28" height="28"/></span><span>Sonjoo</span></a>
<div class="topline-path">
  <div class="project-switch">
    <a bind:this={project} id="project-link" href="/sites" dir="auto">{t('All sites')}</a>
    <button bind:this={switcher} class="icon-button" aria-label={t('Switch site')} aria-haspopup="dialog" aria-controls="project-picker" title={t('Switch site')} onclick={open}><Icon name="chevronDown" size={18}/></button>
  </div>
  <span class="path-separator" aria-hidden="true"><Icon name="chevron" size={18}/></span>
  <strong id="topline-route">{t(title)}</strong>
</div>
<div class="topline-tools">
  <a class="topline-live" href={run?.status === 'running' ? '/activity?' + new URLSearchParams({run: run.runId}) : '/activity'} hidden={run?.status !== 'running'}>
    <span class="local-dot" aria-hidden="true"></span><span id="topline-live-label">{t(run?.source === 'schedule' ? 'Scheduled crawl running' : 'Audit running')}</span>
  </a>
  <details class="appearance" bind:this={themeMenu} onfocusout={e => { if (e.relatedTarget && !themeMenu.contains(e.relatedTarget)) themeMenu.open = false; }}>
    <summary class="icon-button" bind:this={trigger} aria-label={t('Color theme') + ': ' + t(theme[0].toUpperCase()+theme.slice(1))}><Icon name={themes[theme]} size={19}/></summary>
    <fieldset>
      <legend class="sr-only">{t('Color theme')}</legend>
      {#each Object.entries(themes) as [key, symbol]}
        <label><input type="radio" name="color-theme" value={key} checked={key === theme}
          onclick={() => { apply(key, true); dismiss(); }}/>
          <span aria-hidden="true"><Icon name={symbol} size={18}/></span>{t(key[0].toUpperCase()+key.slice(1))}</label>
      {/each}
    </fieldset>
  </details>
</div>

<dialog bind:this={dialog} onclose={() => switcher.focus()} id="project-picker" aria-labelledby="picker-title">
  <div class="row"><h2 id="picker-title">{t('Switch site')}</h2>
    <button class="icon-button" aria-label={t('Close site picker')} onclick={() => dialog.close()}><Icon name="close" size={18}/></button>
  </div>
  <input type="search" aria-label={t('Find a site')} placeholder={t('Find a domain')} autocomplete="off" bind:this={search} bind:value={query}
    oninput={() => results.scrollTop = 0} onkeydown={navigate}/>
  <div id="project-results" bind:this={results}>
    {#if state === 'error'}
      <p role="alert">{t('Could not load sites.')}</p><button onclick={load}>{t('Retry')}</button>
    {:else if state === 'loading'}
      <p role="status">{t('Loading sites…')}</p>
    {:else}
      {#each matches.slice(0,40) as {domain, auditCount} (domain)}
        <a href={siteHref(domain)} aria-current={current === siteHref(domain) ? 'true' : undefined}><SiteMark value={domain}/><bdi>{domain}</bdi>
          <small>{t(auditCount === 1 ? '{count} audit' : '{count} audits', { count: auditCount })}</small></a>
      {:else}
        <p role="status">{t(sites.length ? 'No matching sites.' : 'Save an audit to add a site.')}</p>
      {/each}
      {#if matches.length > 40}<p role="status">{t('Showing the first 40 matches. Refine your search to see more.')}</p>{/if}
    {/if}
  </div>
  <a class="inline-action" href="/sites">{t('Manage all sites')}<Icon name="arrow" size={18}/></a>
</dialog>

<span class="nav-hint" aria-hidden="true" hidden></span>
