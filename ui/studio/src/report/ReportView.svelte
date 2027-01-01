<script>
  import { mount, unmount, onMount, flushSync, untrack } from 'svelte';
  import { api, formatDate, urlDetailRoute } from '../../../workbench/core.js';
  import { language, t } from '../../../workbench/locale.js';
  import { evidence, reportSummary } from '../../../workbench/report.js';
  import { priorityTitle, decodeHash, reportSection } from './rules.js';
  import Header from './Header.svelte';
  import Navigation from './Navigation.svelte';
  import Summary from './Summary.svelte';
  import Issues from './Issues.svelte';
  import SearchConsole from '../integrations/SearchConsole.svelte';
  import Validation from '../explorer/Validation.svelte';

  let { context, site, date, titleAddress, rerun, remember, entries, fixes, tabs, validation } = $props();
  const crawl = $derived(context.result.extras?.crawl?.diagnostics);
  // Keep visited views mounted so filters and the inspector survive hash navigation.
  const sections = new Map();
  for (const [key, title, , unavailable] of untrack(() => tabs)) {
    if (unavailable) continue;
    let section = $state({ title, mounted: false });
    sections.set(key, section);
  }
  let search = $state.raw();
  let activeSection = $state(), underlay = $state(), notice = $state('');
  let sidebar, navigation = $state(), urlOpener;
  let nextReturnId = 0;
  const loaders = {
    'site-architecture': () => import('../architecture/Architecture.svelte'),
    'crawl-explorer': () => import('../explorer/Explorer.svelte'),
    'audit-comparison': () => import('../explorer/Comparison.svelte'),
    'crawl-comparison': () => import('../explorer/Comparison.svelte'),
  };

  onMount(() => {
    if (site) {
      const project = document.getElementById('project-link');
      project.href = '/sites?' + new URLSearchParams({ domain: site });
      project.textContent = site;
    }
    sidebar = mount(Navigation, { target: document.getElementById('section-nav'), props: { tabs, sidebar: true } });
    const initialHash = decodeHash() || (validation ? 'fix-validation' : '');
    queueMicrotask(() => show(initialHash, Boolean(initialHash && reportSection(initialHash)[0])));
    return () => { unmount(sidebar); };
  });

  async function loadModule(section, key, focus) {
    section.error = '';
    section.busy = true;
    try {
      section.component = (await loaders[key]()).default;
      flushSync();
      if (key === 'crawl-comparison' || key === 'audit-comparison') {
        if (key === 'crawl-comparison') context.refreshComparison = section.view.refresh;
        await section.view.start();
      }
      if (activeSection === key) {
        const hash = decodeHash();
        if (focus && section.host.contains(document.activeElement)) moveFocus(section, hash);
        else section.view.openHash?.(hash, false);
      }
    } catch (error) {
      section.component = null;
      section.error = error.message || t('This view could not be loaded.');
    } finally {
      section.busy = false;
    }
  }

  async function openSearch(section) {
    search = await api(context.base + '/search-console').catch(error => ({ error: error.message }));
    flushSync();
    if (activeSection === 'search-console' && document.activeElement === section.host) moveFocus(section);
  }

  function show(hash, focus = false) {
    if (!hash && validation) hash = 'fix-validation';
    const [requested, ruleId] = reportSection(hash);
    if (!requested && activeSection) return;
    const key = sections.has(requested) ? requested : 'report';
    notice = '';
    if (requested && requested !== key) {
      const name = tabs.find(([id]) => id === requested)?.[1] ?? t('That section');
      const reason = requested === 'fix-validation' ? 'a fix validation report'
        : requested === 'audit-comparison' ? 'a saved audit'
        : requested === 'crawl-comparison' ? 'a saved crawl with a URL inventory'
        : 'a crawl with a URL inventory';
      notice = t('The {name} view requires {reason}. Summary opened instead.', { name, reason: t(reason) });
      hash = key;
      history.replaceState(null, '', '#' + key);
    }
    const target = sections.get(key);
    const restoreOpener = focus && activeSection === 'crawl-explorer' && urlOpener?.from === hash
      && urlOpener.element.isConnected;
    // Release the inspector’s native focus trap before restoring the originating link.
    if (activeSection !== key) sections.get(activeSection)?.view?.leave?.();
    activeSection = key;
    const origin = urlDetailRoute(hash)?.from;
    const source = origin === 'validation-' + context.id && validation ? 'fix-validation' : reportSection(origin ?? hash)[0];
    const parent = sections.has(source) ? source : key;
    const sectionLabel = sections.get(parent)?.title ?? target.title;
    sidebar.activate(key, parent);
    navigation.activate(key, parent);
    document.getElementById('topline-route').textContent =
      [sectionLabel, hash.startsWith('crawl-url=') && t('URL details'), date && formatDate(date)].filter(Boolean).join(' / ');
    underlay = origin && parent;
    if (!target.mounted) {
      target.mounted = true;
      if (key === 'search-console') openSearch(target);
      else if (loaders[key]) loadModule(target, key, focus);
    }
    flushSync();
    const selected = target.view?.select?.(ruleId, focus && !restoreOpener, hash);
    if (restoreOpener && (selected || key === 'site-architecture' || key === 'search-console')) {
      if (!selected) target.view?.openHash?.(hash, false);
      urlOpener.element.focus({ preventScroll: true });
      urlOpener.element.scrollIntoView({ block: 'center' });
      urlOpener = undefined;
      return;
    }
    if (selected) return;
    const returnId = history.state?.summaryReturn;
    const opener = key === 'report' && Number.isInteger(returnId) && target.host.querySelector(`[data-return-id="${returnId}"]`);
    if (opener) {
      opener.focus({ preventScroll: true });
      opener.scrollIntoView({ block: 'center' });
      return;
    }
    if (hash === 'ask-sonjoo') {
      let input = document.getElementById('ask-sonjoo');
      if (input instanceof HTMLButtonElement) {
        flushSync(() => input.click());
        input = document.getElementById('ask-sonjoo');
      }
      input.focus({ preventScroll: true });
      input.scrollIntoView({ block: 'center' });
    } else if (focus) moveFocus(target, hash);
  }

  function moveFocus(section, hash = '') {
    const { host } = section;
    if (section.view?.openHash?.(hash)) return;
    const heading = host.querySelector('h2') ?? host;
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
    window.scrollTo(0, 0);
  }

  function follow(event) {
    const anchor = event.target.closest('a[href^="#"]');
    if (!anchor || event.defaultPrevented || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    if (anchor.closest('.summary-layout')) {
      // A report may appear more than once in Back history, with different openers.
      const opener = anchor.closest('.ask-response') ? document.getElementById('ask-sonjoo') : anchor;
      opener.dataset.returnId ??= String(++nextReturnId);
      history.replaceState({ ...history.state, summaryReturn: Number(opener.dataset.returnId) }, '');
      // Keep local search terms out of shareable URLs.
      if (anchor.dataset.search) {
        event.preventDefault();
        history.pushState({ investigation: { search: anchor.dataset.search } }, '', anchor.hash);
        show(decodeHash(), true);
        return;
      }
    }
    const destination = urlDetailRoute(anchor.hash);
    if (destination?.from && ['fix-queue', 'report-findings', 'site-architecture', 'search-console'].includes(activeSection)) {
      urlOpener = { from: destination.from, element: anchor };
    }
    if (anchor.hash === location.hash) {
      show(decodeHash(), true);
    }
  }
</script>

<svelte:document onclick={follow}/>
<svelte:window onhashchange={() => show(decodeHash(), true)}/>
<div class="report-page" id="report" data-section={activeSection}>
  <Header {context} {site} {date} {titleAddress} {rerun} {remember} section={() => reportSection(decodeHash())[0]}/>
  <Navigation bind:this={navigation} {tabs} priority={priorityTitle(fixes)}/>
  <p role="status" class="report-snapshot-note" hidden={!notice}>
    {#if notice}
      {notice}
      {#if site}<a href={'/history?' + new URLSearchParams({domain:site})}>{t('Choose another audit')}</a>
      {:else}<a href="/run">{t('Start a new audit')}</a>{/if}
    {/if}
  </p>
  <div class="report-body">
    {#each sections as [key, section] (key)}
      <section class="report-section" id={key === 'report' ? 'report-overview' : key} tabindex="-1" bind:this={section.host}
        hidden={activeSection !== key && !(underlay === key && section.mounted)} aria-busy={section.busy || undefined}>
        {#if section.mounted}
          {#if key === 'report'}
            {#if (crawl?.stopReason === 'page-limit' || crawl?.stopReason === 'deadline') && crawl.maxPages && Number.isFinite(crawl.coverage?.attempted)}
              <p class="report-snapshot-note">
                {t(crawl.stopReason === 'page-limit' ? 'Page limit reached. More URLs remain.' : 'Crawl time limit reached.')}
                {t('Pages attempted: {count} of {limit}.', { count: crawl.coverage.attempted.toLocaleString(language), limit: crawl.maxPages.toLocaleString(language) })}
                {#if crawl.stopReason === 'page-limit'} <a href={rerun}>{t('Set a higher page limit')}</a>{/if}
              </p>
            {/if}
            <Summary {...reportSummary(context, entries, fixes)}/>
          {:else if key === 'fix-validation'}
            <Validation bind:this={section.view} {context}/>
          {:else if key === 'fix-queue' || key === 'report-findings'}
            <Issues bind:this={section.view} {context} {entries} {fixes} fixQueue={key === 'fix-queue'} linkFix={navigation.linkFix} {evidence}/>
          {:else if key === 'search-console'}
            {#if !search}
              <p role="status">{t('Opening Search Console data…')}</p>
            {:else if search.performance || search.inspection || search.error}
              <SearchConsole {...search} {context}/>
            {:else}
              <div class="empty-state">
                <h2>{t('No search data for this audit')}</h2>
                <p>{t('Choose Search Console or import Pages.csv when starting a new audit.')}</p>
                <a class="button" href={rerun}>{t('Audit again')}</a>
              </div>
            {/if}
          {:else if section.error}
            <header class="report-section-heading"><h2 tabindex="-1">{section.title}</h2></header>
            <p class="report-feedback" role="alert">{section.error}</p>
            <button type="button" class="button" onclick={() => loadModule(section, key, true)}>{t('Retry')}</button>
          {:else if section.component}
            <section.component bind:this={section.view} {context} host={section.host} crawl={key === 'crawl-comparison'}/>
          {:else}
            <p class="route-loading" role="status">{t(key === 'site-architecture' ? 'Loading site architecture…'
              : key === 'crawl-explorer' ? 'Loading crawl inventory…' : 'Loading comparisons…')}</p>
          {/if}
        {/if}
      </section>
    {/each}
  </div>
</div>
