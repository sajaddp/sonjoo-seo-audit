<script lang="ts">
  import { onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import { api, getInfo } from '../../workbench/core.js';
  import { t } from '../../workbench/locale.js';

  const workspace = [
    ['/', 'overview', 'Home'], ['/sites', 'sites', 'Sites'], ['/history', 'reports', 'Reports'],
    ['/activity', 'activity', 'Activity'], ['/schedules', 'schedule', 'Schedules'],
    ['/logs', 'logs', 'Log analysis'], ['/tools', 'code', 'SEO tools']
  ];
  const report = /^\/(audits|runs)\//.test(location.pathname);
  const audit = location.pathname.startsWith('/audits/') ? location.pathname.slice(8) : '';
  const key = 'sonjoo.bookmarks';
  let recent = $state<{domain:string}[]>([]);
  let saved = $state<string[]>([]);
  let localOnly = $state(false);
  let bookmarks: HTMLDialogElement;
  const marked = $derived(saved.includes(audit));
  const label = $derived(t(marked ? 'Remove bookmark' : 'Bookmark report'));
  let pages = $state(false);
  let ready = $state(false);

  function readBookmarks() {
    try {
      const ids = JSON.parse(localStorage.getItem(key) || '[]');
      saved = Array.isArray(ids) ? ids.filter(id => typeof id === 'string' && /^[\w-]+$/.test(id)) : [];
    } catch { saved = []; }
  }
  function toggle(id:string) {
    saved = saved.includes(id) ? saved.filter(item => item !== id) : [id, ...saved];
    try { localStorage.setItem(key, JSON.stringify(saved)); }
    catch { localOnly = true; }
  }
  function searchPages() {
    if (document.querySelector('#crawl-explorer:not([hidden]) #crawl-list-view:not([hidden])')) {
      document.dispatchEvent(new Event('sonjoo:search-pages'));
    } else {
      document.documentElement.dataset.searchPages = 'true';
      location.hash = 'crawl-explorer';
    }
  }
  let version = $state<string>();
  onMount(() => {
    getInfo().then((info: {version: string}) => version = info.version).catch(() => {});
    readBookmarks();
    function projects(event: Event) {
      recent = (event as CustomEvent).detail.slice(0, 6);
      if (!recent.length) readBookmarks();
    }
    document.addEventListener('sonjoo:projects', projects);
    if (!['/', '/sites', '/history', '/schedules'].includes(location.pathname)) {
      api('/api/domains').catch(() => {}); // The project picker provides explicit retry.
    }
    const section = document.getElementById('section-nav')!;
    const observer = new MutationObserver(() => {
      ready = !!section.querySelector('.report-nav');
      pages = !!section.querySelector('a[href="#crawl-explorer"]');
    });
    if (report) observer.observe(section, {childList:true});
    return () => { observer.disconnect(); document.removeEventListener('sonjoo:projects', projects); };
  });
</script>

<svelte:window onstorage={e => { if (!e.key || e.key === key) readBookmarks(); }} />

<div class="rail-top flex items-center justify-between">
  <a class="wordmark" href="/" aria-label={t('Sonjoo workspace')}><img src="/workbench/sonjoo-whiteboard.png" alt="" width="28" height="28"/>Sonjoo</a>
  <button type="button" class="sidebar-close icon-button" aria-label={t('Close navigation')}><Icon name="close" size={19}/></button>
  <button type="button" class="rail-toggle icon-button" aria-label={t('Collapse navigation')} aria-controls="sidebar"><Icon name="panel" size={19}/></button>
</div>
<div class="rail-scroll">
  <nav aria-label={t('Workspace')}>
    <a class="sidebar-new" href="/run"><span><Icon name={'compose'} size={19}/></span>{t('New audit')}</a>
    {#if pages}
      <button data-page-search onclick={searchPages} title={t('Search pages')}><span><Icon name={'search'} size={19}/></span>{t('Search pages')}<kbd dir="ltr">{navigator.platform.includes('Mac') ? '⌘ K' : 'Ctrl K'}</kbd></button>
    {/if}
    {#if ready}
      <a href="#ask-sonjoo" title={t('Search this report')}><span><Icon name={'search'} size={19}/></span>{t('Search this report')}</a>
    {/if}
  </nav>
  <div id="section-nav"></div>
  <nav class="sidebar-nav" aria-label={t('Main navigation')}>
    <details open={!report}>
      <summary title={t('Workspace')}><span><Icon name={'summary'} size={19}/></span>{t('Workspace')}<span><Icon name={'chevronDown'} size={19}/></span></summary>
    {#each workspace as [href, symbol, label]}
      <a {href} title={t(label)}><span><Icon name={symbol} size={19}/></span>{t(label)}</a>
    {/each}
    </details>
  </nav>
  <nav aria-label={t('Saved')}>
    <button onclick={() => bookmarks.showModal()} title={t('Saved')}><span><Icon name={'bookmark'} size={19}/></span>{t('Saved')}</button>
    {#if audit && ready}
      <button onclick={() => toggle(audit)} aria-pressed={marked} title={label} aria-label={label}><span><Icon name={marked ? 'check' : 'plus'} size={19}/></span>{label}</button>
    {/if}
  </nav>
  {#if recent.length}
    <nav class="rail-projects" aria-label={t('Recent projects')}>
      <div class="rail-label">{t('Projects')}</div>
      {#each recent as {domain}}
        <a href={'/sites?' + new URLSearchParams({domain})} title={domain}><span><Icon name={'folder'} size={19}/></span><bdi class="truncate">{domain}</bdi></a>
      {/each}
    </nav>
  {/if}
</div>
<nav class="sidebar-meta" aria-label={t('Resources')}>
  <a href="/donate"><span><Icon name={'heart'} size={19}/></span>{t('Donate to Sonjoo')}</a>
  <a href="/settings"><span><Icon name={'settings'} size={19}/></span>{t('Settings')}</a>
  <details>
    <summary><span><Icon name={'help'} size={19}/></span>{t('Help')}<span><Icon name={'chevronDown'} size={19}/></span></summary>
    <a href="https://sajaddehshiri.ir/sonjoo-seo-audit/"><span><Icon name={'book'} size={19}/></span>{t('Documentation')}</a>
    <a href="https://github.com/sajaddp/sonjoo-seo-audit"><span><Icon name={'code'} size={19}/></span>GitHub</a>
  </details>
</nav>
<div class="sidebar-foot"><span><Icon name={'system'} size={19}/></span>{t('Local workspace')} {#if version}<span id="app-version">v{version}</span>{/if}</div>

<dialog bind:this={bookmarks} aria-labelledby="bookmarks-title" class="bookmarks">
  <header class="flex items-center justify-between"><h2 id="bookmarks-title">{t('Saved')}</h2>
    <button class="icon-button" aria-label={t('Close')} onclick={() => bookmarks.close()}><Icon name="close" size={19}/></button>
  </header>
  {#if localOnly}<p role="status">{t('Bookmarks are only available in this tab.')}</p>{/if}
  {#each saved as id}
    <div class="flex items-center justify-between gap-2">
      <a href={'/audits/' + id} dir="ltr">{id}</a>
      <button class="icon-button" aria-label={t('Remove bookmark') + ' ' + id} onclick={() => toggle(id)}><Icon name="close" size={19}/></button>
    </div>
  {:else}
    <p class="muted">{t('Bookmark a saved report to find it here.')}</p>
  {/each}
</dialog>
