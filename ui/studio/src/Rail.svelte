<script lang="ts">
  import { onMount } from 'svelte';
  import { api, icon } from '../../workbench/core.js';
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
  const glyph = (name:string) => (node:Element) => { node.replaceChildren(icon(name, 19)); };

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
  function shortcut(event:KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k' && !document.querySelector('dialog:modal')) {
      event.preventDefault();
      if (pages) searchPages();
      else document.querySelector<HTMLButtonElement>('[aria-controls="project-picker"]')?.click();
    }
  }
  onMount(() => {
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

<svelte:window onkeydown={shortcut} onstorage={e => { if (!e.key || e.key === key) readBookmarks(); }} />

<div class="rail-top flex items-center justify-between">
  <a class="wordmark" href="/" aria-label={t('Sonjoo workspace')}><img src="/workbench/sonjoo-whiteboard.png" alt="" width="28" height="28"/>Sonjoo</a>
  <button type="button" class="sidebar-close icon-button" aria-label={t('Close navigation')} {@attach glyph('close')}></button>
  <button type="button" class="rail-toggle icon-button" aria-label={t('Collapse navigation')} aria-controls="sidebar" {@attach glyph('panel')}></button>
</div>
<div class="rail-scroll">
  <nav aria-label={t('Workspace')}>
    <a class="sidebar-new" href="/run"><span {@attach glyph('compose')}></span>{t('New audit')}</a>
    {#if pages}
      <button data-page-search onclick={searchPages} title={t('Search pages')}><span {@attach glyph('search')}></span>{t('Search pages')}<kbd dir="ltr">{navigator.platform.includes('Mac') ? '⌘ K' : 'Ctrl K'}</kbd></button>
    {/if}
    {#if ready}
      <a href="#ask-sonjoo" title={t('Ask Sonjoo')}><span {@attach glyph('spark')}></span>{t('Ask Sonjoo')}</a>
    {/if}
  </nav>
  <div id="section-nav"></div>
  <nav class="sidebar-nav" aria-label={t('Main navigation')}>
    <details open={!report}>
      <summary title={t('Workspace')}><span {@attach glyph('summary')}></span>{t('Workspace')}<span {@attach glyph('chevronDown')}></span></summary>
    {#each workspace as [href, symbol, label]}
      <a {href} title={t(label)}><span {@attach glyph(symbol)}></span>{t(label)}</a>
    {/each}
    </details>
  </nav>
  <nav aria-label={t('Saved')}>
    <button onclick={() => bookmarks.showModal()} title={t('Saved')}><span {@attach glyph('bookmark')}></span>{t('Saved')}</button>
    {#if audit && ready}
      <button onclick={() => toggle(audit)} aria-pressed={marked} title={label} aria-label={label}><span {@attach glyph(marked ? 'check' : 'plus')}></span>{label}</button>
    {/if}
  </nav>
  {#if recent.length}
    <nav class="rail-projects" aria-label={t('Recent projects')}>
      <div class="rail-label">{t('Projects')}</div>
      {#each recent as {domain}}
        <a href={'/sites?' + new URLSearchParams({domain})} title={domain}><span {@attach glyph('folder')}></span><bdi class="truncate">{domain}</bdi></a>
      {/each}
    </nav>
  {/if}
</div>
<nav class="sidebar-meta" aria-label={t('Resources')}>
  <a href="/donate"><span {@attach glyph('heart')}></span>{t('Donate to Sonjoo')}</a>
  <a href="/settings"><span {@attach glyph('settings')}></span>{t('Settings')}</a>
  <details>
    <summary><span {@attach glyph('help')}></span>{t('Help')}<span {@attach glyph('chevronDown')}></span></summary>
    <a href="https://sajaddehshiri.ir/sonjoo-seo-audit/"><span {@attach glyph('book')}></span>{t('Documentation')}</a>
    <a href="https://github.com/sajaddp/sonjoo-seo-audit"><span {@attach glyph('code')}></span>GitHub</a>
  </details>
</nav>
<div class="sidebar-foot"><span {@attach glyph('system')}></span>{t('Local workspace')} <span id="app-version" hidden></span></div>

<dialog bind:this={bookmarks} aria-labelledby="bookmarks-title" class="bookmarks">
  <header class="flex items-center justify-between"><h2 id="bookmarks-title">{t('Saved')}</h2>
    <button class="icon-button" aria-label={t('Close')} onclick={() => bookmarks.close()} {@attach glyph('close')}></button>
  </header>
  {#if localOnly}<p role="status">{t('Bookmarks are only available in this tab.')}</p>{/if}
  {#each saved as id}
    <div class="flex items-center justify-between gap-2">
      <a href={'/audits/' + id} dir="ltr">{id}</a>
      <button class="icon-button" aria-label={t('Remove bookmark') + ' ' + id} onclick={() => toggle(id)} {@attach glyph('close')}></button>
    </div>
  {:else}
    <p class="muted">{t('Bookmark a saved report to find it here.')}</p>
  {/each}
</dialog>
