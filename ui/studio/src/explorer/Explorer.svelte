<script>
  import { onDestroy, tick, untrack } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import { api, indexabilityNames, reportHref, safeAddress, siteArchitectureHref, statusClasses, urlDetailHref, urlDetailRoute } from '../../../workbench/core.js';
  import { inventoryKeys, pageSizes, shareable } from '../../../workbench/inventory.js';
  import { t } from '../../../workbench/locale.js';
  import Analytics from '../integrations/Analytics.svelte';
  import InspectionBatch from '../integrations/InspectionBatch.svelte';
  import LandingPages from '../integrations/LandingPages.svelte';
  import Redirects from '../integrations/Redirects.svelte';
  import SelectionEvidence from './SelectionEvidence.svelte';
  import LocalEvidence from './LocalEvidence.svelte';
  import Icon from '../Icon.svelte';
  import Inventory from './Inventory.svelte';
  import Inspector from './Inspector.svelte';
  import Bands from './Bands.svelte';
  import { depthMeasures } from '../../../workbench/distributions.js';
  import Distributions from './Distributions.svelte';
  import Performance from './Performance.svelte';
  import Segments from './Segments.svelte';
  import CrawlCoverage from './CrawlCoverage.svelte';
  import SocialMetadata from './SocialMetadata.svelte';
  import PromptReview from './PromptReview.svelte';

  let { context } = $props();
  const endpoint = untrack(() => context.base + '/crawl');
  const address = untrack(() => context.result.url ?? context.audit?.startUrl);
  const site = safeAddress(address);
  let depthPanel;
  let loading = $state(true);
  let depthOpen = $state(false);
  let grid = $state(), inspector, prompts, charts, performance = $state(), social;
  const narrow = new MediaQuery('(max-width: 760px)');
  let roster, toolsTitle, redirects, evidence, opener;
  let applied = $state.raw(new URLSearchParams());
  let scope = $state.raw(null);
  let rosterStarted = $state(false);
  let selected = $state.raw(null);
  let detail = $state.raw(null);
  let failure = $state('');
  let request;
  let shared, sharedLayout;
  let invalidView = $state(false);
  let columns = $state.raw([]);
  let share = $state(false);
  let link = $state();
  let copyStatus = $state('');
  let view = $derived.by(() => {
    if (!share || !grid) return null;
    const url = new URL(location.pathname, location.origin);
    url.hash = 'crawl-explorer';
    const params = new URLSearchParams([...applied].filter(([key, value]) => shareable(key, value)));
    params.set('columns', (columns.length ? columns : grid.preferences().visible).join(','));
    url.searchParams.set('view', params.toString());
    return { href: url.href, description: [...params].map(([key, value]) => key + ' = ' + value).join(' · ') };
  });
  const selection = () => applied;
  let inspections = $state(), landingStarted = $state(false), evidenceStarted = $state(false);
  let insights;

  const raw = new URLSearchParams(location.search).get('view');
  if (raw !== null && location.hash === '#crawl-explorer' && !untrack(() => context.retained)) {
    const query = new URLSearchParams(raw.slice(0, 2000));
    const visible = (query.get('columns') || '').split(',');
    const valid = raw.length <= 2000 && query.getAll('columns').length === 1 && visible.includes('url')
      && visible.every(key => inventoryKeys.includes(key));
    query.delete('columns');
    if (valid && [...query].every(([key, value]) => shareable(key, value) && query.getAll(key).length === 1)) shared = { query, visible };
    else invalidView = true;
  }

  onDestroy(() => request?.abort());

  async function copy() {
    const current = view.href;
    try {
      await navigator.clipboard.writeText(current);
      if (view?.href === current) copyStatus = t('Copied');
    } catch {
      if (view?.href !== current) return;
      link.select();
      copyStatus = t('Copy the selected link manually.');
    }
  }

  function rememberList() {
    if (location.hash !== '#crawl-explorer' && !location.hash.startsWith('#crawl-explorer?')) return;
    const { limit, offset } = grid.current();
    const route = new URL(location.href);
    route.searchParams.delete('view');
    // Keep chart links shareable, but keep custom filters private to this history entry.
    if (route.hash !== '#crawl-explorer?' + applied) route.hash = 'crawl-explorer';
    history.replaceState({ selection: applied.toString(), offset, limit, social: social.snapshot(),
      sharedLayout: sharedLayout && grid.preferences() }, '', route);
  }

  function onloadstart(filtersChanged) {
    loading = true;
    charts.close();
    performance?.close();
    share = false;
    redirects.close();
    prompts.setBlocked(filtersChanged);
  }

  function onlayout() {
    columns = grid.preferences().visible;
    copyStatus = '';
  }

  function onloaded(data, first, changed, filtersChanged) {
    if (changed) applied = grid.current().applied;
    if (changed || (first && context.crawlSelection?.size)) {
      context.crawlSelection = applied;
      context.refreshComparison?.();
    }
    onlayout();
    if (first) scope = { coverage: data.coverage, mode: data.scope?.mode, invalidRows: data.invalidRows };
    const savedSocial = first && history.state?.social;
    if (savedSocial) social.restore(savedSocial);
    rememberList();
    if (changed) {
      insights.refresh();
      if (inspections) inspections.reset();
      if (filtersChanged) prompts.reset();
      else prompts.reorder();
      if (!savedSocial) social.refresh();
    }
  }

  function focusItem(item, block = 'nearest') {
    if (!item?.isConnected || item.closest('[hidden]')) return;
    item.focus({ preventScroll: true });
    item.scrollIntoView({ block, inline: 'nearest' });
  }

  async function showPanel(panel) {
    panel.open = true;
    await tick();
    focusItem(panel.querySelector('summary'), 'start');
  }

  function focusDetail() {
    if (selected.ruleId || selected.from === 'search-console') {
      const issues = evidence.querySelector('.url-detail-issue[data-selected] h4') ?? evidence.querySelector('#crawl-url-findings-title');
      if (issues) {
        issues.tabIndex = -1;
        focusItem(issues, selected.ruleId ? 'start' : 'center');
        return;
      }
    }
    focusItem(evidence.querySelector('#crawl-url-title'));
  }

  async function inspect(route, focus) {
    request?.abort();
    request = new AbortController();
    const { signal } = request;
    const { url, ruleId } = route;
    selected = route;
    detail = null;
    failure = '';
    await tick();
    if (signal.aborted) return;
    const pending = evidence.querySelector('#crawl-url-title');
    if (focus) focusItem(pending);
    const getDetail = (params = {}) => api(endpoint + '?' + new URLSearchParams({ url, view: 'detail', ...params }), { signal });
    try {
      const [{ default: Component }, payload] = await Promise.all([import('./UrlDetail.svelte'), getDetail()]);
      // Validation can point beyond the first page. Keep only the matching page.
      if (ruleId && payload.findings?.state === 'measured') {
        let page = payload.findings;
        for (let offset = 0; page.items.length && offset < page.total; offset += page.items.length) {
          if (offset) page = await getDetail({ section: 'findings', offset });
          if (page.items.some(issue => issue.ruleId === ruleId)) {
            payload.findings = { ...page, offset };
            break;
          }
        }
      }
      if (signal.aborted) return;
      const shouldFocus = focus && [pending, document.body].includes(document.activeElement);
      const origin = !route.from && opener?.isConnected && opener.dataset.crawlUrl === url ? opener.dataset : null;
      detail = { Component, payload, options: {
        from: route.from,
        reason: origin?.reason, topic: origin?.topic,
        indexFilter: !route.from && (applied.has('indexability') || applied.has('canonicalState')),
        context, coverage: scope?.coverage ?? context.result.extras?.crawlIndex?.coverage, selectedRule: ruleId, ruleHref: context.ruleHref,
        urlHref: next => urlDetailHref(next, selected?.from),
        loadSection: (section, offset, limit) => getDetail({ section, offset, limit }),
      } };
      await tick();
      if (!signal.aborted && shouldFocus) focusDetail();
    } catch (error) {
      if (!signal.aborted) failure = error.message || t('URL evidence unavailable');
    }
  }

  export function leave() {
    if (!selected) return;
    request?.abort();
    inspector.close();
    selected = detail = null;
    grid.selectUrl(null);
  }

  export function openHash(hash, focus = true) {
    const route = urlDetailRoute(hash);
    if (route) {
      const { url, from, ruleId } = route;
      const validationId = from?.startsWith('validation-') && from.slice('validation-'.length);
      const href = validationId ? reportHref(validationId) + '#fix-validation' : from ? '#' + from : '#crawl-explorer';
      const label = validationId ? 'Back to validation' : from === 'search-console' ? 'Back to Search Console'
        : from?.startsWith('fix-') ? 'Back to prioritized fixes'
        : (from === 'site-architecture' || from?.startsWith('site-architecture?'))
          ? 'Back to Site Architecture' : from ? 'Back to all checks' : 'Back to URL list';
      const origin = document.activeElement;
      const row = grid.selectUrl(url);
      if (roster.contains(origin) && origin.dataset.crawlUrl === url) opener = origin;
      else if (!selected) opener = row;
      inspector.show(href, t(!from && opener?.isConnected && opener.dataset.reason ? 'Back to analysis' : label));
      if (url === selected?.url && selected.ruleId === ruleId && !failure) {
        selected = route;
        if (focus) focusDetail();
      } else inspect(route, focus);
      return true;
    }
    const returning = Boolean(selected);
    leave();
    if (document.documentElement.dataset.searchPages) {
      delete document.documentElement.dataset.searchPages;
      tick().then(grid.focusSearch);
    }
    rosterStarted = true;
    if (shared) {
      const { query, visible } = shared;
      shared = null;
      sharedLayout = { visible };
      grid.restore(query, 0, undefined, sharedLayout, true);
      return true;
    }
    const { offset, total, limit } = grid.current();
    const drill = /^crawl-explorer\?(statusClass|indexability|measurement)=([a-z0-9-]+)$/.exec(hash);
    const chart = drill && (drill[1] === 'measurement' ? drill[2] === 'measured'
      : Object.hasOwn(drill[1] === 'statusClass' ? statusClasses : indexabilityNames, drill[2]));
    const saved = history.state;
    if (total == null) sharedLayout = saved?.sharedLayout;
    const query = new URLSearchParams(chart ? { [drill[1]]: drill[2] } : saved?.selection ?? applied);
    const start = Number.isSafeInteger(saved?.offset) && saved.offset >= 0 ? saved.offset : chart ? 0 : offset;
    const size = pageSizes.includes(saved?.limit) ? saved.limit : limit;
    if (!grid.restore(query, start, size, total == null ? sharedLayout : null)) rememberList();
    if (chart || returning) {
      if (focus) tick().then(() => focusItem(returning && opener?.isConnected ? opener : roster.querySelector('#crawl-results-title')));
      return true;
    }
    return false;
  }
</script>

{#snippet relatedViews()}
  {#if !context.retained}<a href="#crawl-comparison"><Icon name="compare" size={16}/> {t('Compare crawl URLs')}</a>{/if}
  {#if context.architectureAvailable}<a href={siteArchitectureHref()}><Icon name="scope-crawl" size={16}/> {t('Open Site Architecture')}</a>{/if}
{/snippet}

<div class="investigation-crawl">
  <div id="crawl-list-view" class="investigation-stack" bind:this={roster} hidden={!!selected && (!rosterStarted || !!selected.from)}>
    {#if invalidView}<p role="alert">{t('Shared view unavailable. A column or filter is invalid. Showing the saved report.')}</p>{/if}
    <header class="report-section-heading investigation-heading">
      <h2 tabindex="-1">{t('Crawl Explorer')}</h2>
      <div class="inventory-links">
        {#if !narrow.current}{@render relatedViews()}{/if}
      </div>
    </header>
    <div class="inventory-links inventory-shortcuts" role="group" aria-label={t('Page tools')}>
      {#if !context.retained}<button type="button" disabled={loading || !scope} onclick={() => showPanel(performance.showOverview())}>{t('Performance')}</button>{/if}
      <button type="button" disabled={loading || !scope} onclick={() => showPanel(insights.showLinks())}>{t('Links')}</button>
      <button type="button" disabled={loading || !scope} onclick={() => showPanel(depthPanel)}>{t('Depth')}</button>
      <button type="button" disabled={loading || !scope} onclick={() => showPanel(charts.disclosure())}>{t('Page distributions')}</button>
      <button type="button" onclick={() => focusItem(toolsTitle, 'start')}>{t('More tools')}</button>
    </div>
    <Inventory bind:this={grid} {endpoint} pdfAvailable={context.pdfAvailable} {onloaded} {onloadstart} {onlayout} onsettled={() => { loading = false; prompts.setBlocked(false); }}/>
    <div class="row justify-between">
      <h3 tabindex="-1" bind:this={toolsTitle}>{t('Page tools')}</h3>
      <button type="button" class="inline-action" onclick={() => grid.focusSearch()}>{t('Back to URL list')}</button>
    </div>
    {#if narrow.current}<div class="inventory-links">{@render relatedViews()}</div>{/if}
    <div class="inventory-tools">
      {#if site}<Segments {grid} {site} profile={context.result.run?.siteProfile}/>{/if}
      <details class="investigation-disclosure" id="ai-content-review">
        <summary><span>{t('AI content review')}</span><Icon name="chevronDown" size={15}/></summary>
        <div class="investigation-disclosure-body"><PromptReview bind:this={prompts} {endpoint} {selection}/></div>
      </details>
      <SelectionEvidence bind:this={insights} {endpoint} {selection} {address}/>
      <SocialMetadata bind:this={social} {context} {endpoint} {selection} remember={rememberList}/>
      <Redirects bind:this={redirects} {endpoint} {selection} {address}/>
      {#if !context.retained}
        <Performance bind:this={performance} {context} {selection}/>
        <details class="investigation-disclosure">
          <summary><span>{t('Google data and local files')}</span><Icon name="chevronDown" size={15}/></summary>
          <div class="investigation-disclosure-body">
            <details class="investigation-disclosure"><Analytics {endpoint} {selection}/></details>
            <details class="investigation-disclosure" id="inspection-batch">
              <summary><span>{t('URL inspection')}</span><Icon name="chevronDown" size={15}/></summary>
              <div class="investigation-disclosure-body"><div class="stack"><InspectionBatch bind:this={inspections} base={context.base} {selection}/></div></div>
            </details>
            <details class="investigation-disclosure" id="landing-pages" ontoggle={event => landingStarted ||= event.currentTarget.open}>
              <summary><span>{t('Find orphan pages')}</span><Icon name="chevronDown" size={15}/></summary>
              <div class="investigation-disclosure-body">
                {#if landingStarted}<div class="stack"><LandingPages base={context.base} result={context.result} audit={context.audit} id={context.id}/></div>{/if}
              </div>
            </details>
            <details class="investigation-disclosure" id="crawl-evidence" ontoggle={event => evidenceStarted ||= event.currentTarget.open}>
              <summary><span>{t('URL evidence · Local files')}</span><Icon name="chevronDown" size={15}/></summary>
              <div class="investigation-disclosure-body">
                {#if evidenceStarted}<LocalEvidence base={context.base} {selection}/>{/if}
              </div>
            </details>
          </div>
        </details>
        <details class="investigation-disclosure" bind:open={share}>
          <summary><span>{t('Share page view')}</span><Icon name="chevronDown" size={15}/></summary>
          <div class="investigation-disclosure-body">
            {#if view}
              <div class="stack">
                <p>{t('Same dashboard and saved audit access required. Free-text searches and private filters are omitted.')}</p>
                <code>{view.description}</code>
                <input readonly value={view.href} aria-label={t('View link')} bind:this={link} dir="ltr"/>
                <button type="button" onclick={copy}>{t('Copy view link')}</button>
                <span role="status">{copyStatus}</span>
              </div>
            {/if}
          </div>
        </details>
      {/if}
    </div>
    <details class="investigation-disclosure" bind:this={depthPanel} bind:open={depthOpen}>
      <summary>{t('URL distribution by depth')}</summary>
      {#if depthOpen}
        <div class="stack investigation-disclosure-body">
          <p>{t('Each seed starts at depth 0. Scheduling depth can differ from the shortest link path from the crawl entry. A list crawl may have no single entry. 10+ groups all levels from 10 onwards.')}</p>
          <Bands {endpoint} {selection} measures={depthMeasures(scope?.mode)} label={t('URL distribution by depth')} switchable/>
        </div>
      {/if}
    </details>
    <Distributions bind:this={charts} {endpoint} {selection}/>
    {#if scope}<CrawlCoverage {...scope}/>{/if}
  </div>
  <Inspector bind:this={inspector}>
    <div class="investigation-inspector-content" bind:this={evidence} aria-busy={selected && !detail && !failure ? 'true' : undefined}>
      {#if detail}
        <detail.Component payload={detail.payload} options={detail.options}/>
      {:else if selected}
        <h2 id="crawl-url-title" tabindex="-1">{t(failure ? 'URL evidence unavailable' : 'Loading URL evidence…')}</h2>
        {#if failure}
          <p class="investigation-notice investigation-problem" role="alert">{failure}</p>
          <button type="button" onclick={() => inspect(selected, true)}>{t('Retry opening URL')}</button>
        {/if}
      {/if}
    </div>
  </Inspector>
</div>
