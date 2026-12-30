<script>
  import { tick, onMount } from 'svelte';
  import { api, safeAddress, savedSegments } from '../../../workbench/core.js';
  import { directoryHierarchy, discoveryWindow, exportMap } from '../../../workbench/architecture-graph.js';
  import { isolateLtr, t } from '../../../workbench/locale.js';
  import { address, indexabilityNames, issueNames, pageSize, quantity, scopeHash, scopeNotes, status, statusMessage } from './model.js';
  import DataTable from '../integrations/DataTable.svelte';
  import Filters from './Filters.svelte';
  import Clusters from './Clusters.svelte';
  import { colorModes, legend } from './colors.js';
  import Graph from './Graph.svelte';
  import Sunburst from './Sunburst.svelte';
  import Inspector from './Inspector.svelte';

  let { host, context } = $props();
  const endpoint = $derived(context.base + '/crawl');
  const site = $derived(safeAddress(context.result.url ?? context.audit?.startUrl));
  const segments = $derived(site ? savedSegments('sonjoo.inventory.segments.' + new URL(site).origin)
    .filter(entry => !entry.profile || entry.profile === context.result.run?.siteProfile?.id) : []);
  const defaults = { statusClass: '', indexability: '', issue: '', group: '', depth: '', schedulingDepth: '', segment: '' };
  let cluster = $state(null);
  let loadedSearch = $state('');
  let graph;
  let root = $state(), radial = $state(), inspector = $state(), heading = $state();
  let fullscreen = $state(t('Full screen'));
  let mode = $state('overview');
  let color = $state('status');
  let fields = $state.raw(defaults);
  let search = $state('');
  let expanded = $state(false);
  let data = $state.raw(null);
  let nodes = $state.raw(new Map());
  let selectedUrl = $state();
  let focusedUrl = $state();
  let start = $state();
  let folder = $state('');
  const branches = $derived(mode === 'directory-map' ? directoryHierarchy([...nodes.values()]).branches : null);
  let branchUrls = $state.raw(null);
  let offset = $state(0);
  let renderedHash = $state();
  let observedDistances = $state(null);
  let loading = $state(false);
  let error = $state('');
  let controller, searchTimer;
  const hasNodes = $derived(nodes.size > 0);
  const pending = $derived(loading || search.trim() !== loadedSearch);
  const lens = $derived(!!focusedUrl && data?.focused?.url === focusedUrl);
  const crawl = $derived(mode === 'crawl' || mode === 'radial');
  const circular = $derived(mode === 'sunburst' || mode === 'radial');
  const distance = $derived(observedDistances !== false);
  const depthLabel = $derived(t(distance ? 'Link distance' : 'Recorded crawl depth'));
  const rows = $derived(branchUrls ? branchUrls.map(url => nodes.get(url)) : [...nodes.values()]);
  const pathTitle = $derived(crawl && (start && nodes.has(start)
    ? t('Exploratory tree · visible followed links from {url}', { url: address(nodes.get(start)) })
    : t('Recorded first discovery · separate roots include URLs without a visible parent')));
  const progress = $derived(loading ? t('Loading architecture view…') : error ? ''
    : branches && hasNodes ? t('URLs on map: {count} · Window {range} of {total} matches', {
      count: quantity(rows.length), range: isolateLtr(quantity(offset + 1) + '–' + quantity(offset + nodes.size)), total: quantity(data.matches),
    }) : data ? statusMessage(data, nodes.size, lens, offset) : 'Loading site architecture…');

  onMount(() => {
    function exit(event) {
      if (document.fullscreenElement === root && event.target.closest('a[href^="#"]')) document.exitFullscreen();
    }
    function changed() {
      fullscreen = document.fullscreenElement === root ? t('Exit full screen') : t('Full screen');
    }
    root.addEventListener('fullscreenchange', changed);
    root.addEventListener('click', exit);
    return () => {
      clearTimeout(searchTimer);
      controller?.abort();
      root.removeEventListener('click', exit);
      root.removeEventListener('fullscreenchange', changed);
    };
  });

  async function toggleFullscreen() {
    try {
      if (document.fullscreenElement === root) await document.exitFullscreen();
      else await root.requestFullscreen();
    } catch { fullscreen = t('Full screen unavailable'); }
  }

  function download(format) {
    if (pending || error || !hasNodes) return;
    const caption = [pathTitle, progress, branches && 'Up to six levels', folder && folder.slice(7),
      circular && branchUrls && radial.querySelector('h3').textContent,
      circular && branchUrls && branchUrls.length + ' URLs in branch'].filter(Boolean).join(' · ');
    exportMap({ mode, color, nodes: rows, edges: data.edges, focusUrl: focusedUrl, selectedUrl,
      radial: circular && branchUrls ? radial : null, caption }, format);
  }

  function changeMode(value) {
    if (value === mode) return;
    clearTimeout(searchTimer);
    const wasLens = mode === 'network';
    cluster = null;
    mode = value;
    focusedUrl = value === 'network' ? selectedUrl : undefined;
    if (wasLens || focusedUrl || value === 'overview' || data?.clusters) offset = 0;
    load();
  }

  function drill(index) {
    cluster = index === cluster ? null : index;
    offset = 0;
    load();
  }

  function refreshView() {
    clearTimeout(searchTimer);
    cluster = null;
    if (mode === 'network') mode = 'hierarchy';
    focusedUrl = undefined;
    offset = 0;
    load();
  }

  function find(value, immediately = false) {
    search = value;
    clearTimeout(searchTimer);
    if (immediately) refreshView();
    else searchTimer = setTimeout(refreshView, 300);
  }

  function setFilter(key, value) {
    fields = { ...fields, [key]: value };
    refreshView();
  }

  function changePage(step) {
    offset += step * pageSize;
    load({ focusResults: true });
  }

  function explore(url) {
    clearTimeout(searchTimer);
    cluster = null;
    mode = 'network';
    focusedUrl = selectedUrl = url;
    offset = 0;
    load({ focusGraph: true });
  }

  async function selectUrl(url, focus = false) {
    if (!nodes.has(url) || url === selectedUrl && !focus) return;
    selectedUrl = url;
    rememberView();
    if (!circular) graph.select(url, { scroll: focus });
    if (focus) {
      await tick();
      inspector.focus();
    }
  }

  function rememberView() {
    if (host.hidden) return;
    history.replaceState({ architecture: { mode, color, cluster, folder, start, selectedUrl, focusedUrl, offset, search,
      values: fields, observedDistances, expanded, segment: segments[fields.segment]?.query } }, '');
  }

  function showMap() {
    if (!data.nodes.some(node => node.url === start)) start = undefined;
    if (!data.coverage.graphAvailable && ['network', 'force'].includes(mode)) mode = 'hierarchy';
    nodes = discoveryWindow(data.nodes, data.edges, crawl ? start : undefined);
    // Use the window position to tell redacted variants apart, even after drilling down.
    for (const [index, node] of data.nodes.entries()) {
      if (node.queryRedacted) nodes.get(node.url).variant = offset + index + 1;
    }
    selectedUrl = [selectedUrl, focusedUrl, data.scope.entry].find(url => nodes.has(url)) ?? nodes.keys().next().value;
    if (circular) branchUrls = nodes.size ? [...nodes.keys()] : null;
    else showFolder(folder);
  }

  function showFolder(id) {
    folder = branches?.has(id) ? id : '';
    branchUrls = branches?.get(folder)?.urls ?? null;
    if (branchUrls && !branchUrls.includes(selectedUrl)) selectedUrl = branchUrls[0];
    graph.update({ mode, nodes: rows, edges: data.edges, focusUrl: focusedUrl, selectedUrl });
  }

  function openFolder(id) {
    if (pending) return;
    showFolder(id);
    rememberView();
  }

  function selectBranch(urls, browse) {
    branchUrls = urls;
    if (!urls.includes(selectedUrl)) selectUrl(urls[0]);
    if (browse) heading.focus();
  }

  async function changeRoot(url) {
    start = url;
    showMap();
    rememberView();
    await tick();
    inspector.focus();
  }

  async function load({ focusResults = false, focusGraph = false, restoreFolder = '' } = {}) {
    folder = restoreFolder;
    const params = new URLSearchParams({ view: 'architecture', limit: String(pageSize) });
    if (search.trim()) params.set('q', search.trim());
    for (const [key, value] of Object.entries(fields)) {
      if (!value) continue;
      if (key === 'segment') {
        for (const [name, term] of new URLSearchParams(segments[value].query)) {
          if (!['order', 'sort'].includes(name)) params.set('segment.' + name, term);
        }
      } else if (key === 'schedulingDepth') params.set('depth', value);
      else if (key === 'depth' && distance) params.set('linkDistance', value);
      else if (key === 'issue' && value === 'deep' && distance) params.set(key, 'deep-links');
      else params.set(key, value);
    }
    if (mode === 'overview') {
      params.set('overview', '1');
      if (cluster != null) params.set('cluster', cluster);
    }
    if (focusedUrl) params.set('focus', focusedUrl);
    if (offset) params.set('offset', offset);
    controller?.abort();
    const current = controller = new AbortController();
    loading = true;
    error = '';
    try {
      const next = await api(endpoint + '?' + params, { signal: current.signal });
      if (current.signal.aborted || !root?.isConnected) return;
      const historicalDeepLink = observedDistances === null && fields.issue === 'deep' && !Object.hasOwn(next, 'linkDistances');
      observedDistances = Object.hasOwn(next, 'linkDistances');
      if (historicalDeepLink) {
        await load({ focusResults, focusGraph });
        return;
      }
      loadedSearch = params.get('q') ?? '';
      if (color === 'score' && next.coverage.linkScoresAvailable === false) color = 'status';
      data = next;
      showMap();
      rememberView();
      await tick();
      if (current.signal.aborted || host.hidden) return;
      if (focusResults && hasNodes) heading.focus({ preventScroll: true });
      if (focusGraph && selectedUrl) graph.select(selectedUrl, { focus: true });
    } catch (reason) {
      if (!current.signal.aborted && root?.isConnected) error = reason.message || t('This view could not be loaded.');
    } finally {
      if (current === controller) loading = false;
    }
  }

  export function openHash(hash) {
    if (hash !== scopeHash && !hash.startsWith(scopeHash + '?')) return false;
    if (renderedHash !== hash) {
      clearTimeout(searchTimer);
      const params = new URLSearchParams(hash.slice(scopeHash.length + 1));
      focusedUrl = params.get('url') || undefined;
      selectedUrl = focusedUrl;
      search = '';
      const issue = params.get('issue');
      const values = { ...defaults, issue: Object.hasOwn(issueNames, issue) ? issue : '' };
      offset = 0;
      mode = focusedUrl ? 'network' : 'overview';
      cluster = null;
      const saved = history.state?.architecture;
      if (saved && ['overview', 'hierarchy', 'network', 'crawl', 'radial', 'directory', 'directory-map', 'sunburst', 'force'].includes(saved.mode)) {
        mode = saved.mode;
        color = Object.hasOwn(colorModes, saved.color) ? saved.color : 'status';
        search = saved.search;
        selectedUrl = saved.selectedUrl;
        start = saved.start;
        focusedUrl = saved.focusedUrl;
        observedDistances = saved.observedDistances;
        offset = saved.offset;
        expanded = saved.expanded;
        if (segments[saved.values.segment]?.query === saved.segment) cluster = saved.cluster ?? null;
        else offset = 0;
        for (const key of Object.keys(defaults)) {
          const value = saved.values[key];
          if (value && (key !== 'segment' || segments[value]?.query === saved.segment)) values[key] = value;
        }
      }
      fields = values;
      renderedHash = hash;
      load({ restoreFolder: mode === 'directory-map' ? saved.folder : '' });
    } else if (error) load();
    else rememberView();
    return false;
  }
</script>

<div class="architecture-explorer" bind:this={root}>
  <header class="report-section-heading architecture-header">
    <h2 tabindex="-1">{t('Site Architecture Explorer')}</h2>
    <div class="row">
      <a href="#crawl-explorer">{t('Browse URL inventory')}</a>
      {#if document.fullscreenEnabled}<button type="button" onclick={toggleFullscreen}>{fullscreen}</button>{/if}
    </div>
  </header>
  <div class="architecture-instruments">
    <Filters {data} {mode} {distance} {depthLabel} {segments} {fields} {search} {expanded} {hasNodes}
      {changeMode} {find} {setFilter} clear={() => { fields = defaults; refreshView(); }}
      toggle={() => { expanded = !expanded; rememberView(); }}/>
    {#if mode === 'overview' && data?.clusters && !error}
      <Clusters {data} {cluster} {drill} loading={pending} visible={nodes.size}/>
    {/if}
    <div class="architecture-color row" hidden={!hasNodes || !!error}>
      <label>{t('Color map by')}
        <select value={color} onchange={event => { color = event.currentTarget.value; rememberView(); }}>
          {#each Object.entries(colorModes) as [key, name]}<option value={key} disabled={key === 'score' && data?.coverage.linkScoresAvailable === false}>{name}</option>{/each}
        </select>
      </label>
      {#each legend(color, circular) as [name, fill]}
        <span><i style:background={fill}></i><bdi>{name}</bdi></span>
      {/each}
      {#if circular && color !== 'status'}<span>{t('Mixed branches contain several color bands.')}</span>{/if}
    </div>
    {#if branches?.size && !error}
      <div class="architecture-color row">
        <label>{t('Virtual folder')}
          <select dir="ltr" value={folder} disabled={pending} onchange={event => openFolder(event.currentTarget.value)}>
            <option value="">{t('All folders')}</option>
            {#each [...branches.keys()].sort() as id}
              <option value={id}>{id.slice(7)} · {t('{count} in this window', {count: quantity(branches.get(id).urls.length)})}</option>
            {/each}
          </select>
        </label>
        <button type="button" disabled={!folder || pending} onclick={() => openFolder('')}>{t('Reset')}</button>
      </div>
    {/if}
    <div class="architecture-readout">
      <p class="architecture-status" role="status">{progress}</p>
      <button type="button" hidden={!hasNodes || !!error} onclick={() => heading.focus()}>{t('Jump to URL table')}</button>
      <div class="architecture-actions" hidden={loading || !!error || !hasNodes}>
        {#each ['svg', 'html'] as format}
          <button type="button" disabled={pending} onclick={() => download(format)}>{t('Export ') + format.toUpperCase()}</button>
        {/each}
      </div>
    </div>
    <p class="architecture-note">{data ? scopeNotes(data, mode, distance, pathTitle, fields.issue) : ''}</p>
  </div>
  {#if error}
    <div class="architecture-note">
      <p role="alert">{error}</p>
      <button type="button" onclick={() => load()}>{t('Retry loading architecture')}</button>
      {#if focusedUrl}<button type="button" onclick={refreshView}>{t('Browse all matching URLs')}</button>{/if}
    </div>
  {/if}
  <div class="architecture-workspace" hidden={!hasNodes || !!error} aria-busy={loading || undefined}>
    <div class="architecture-diagram-panel">
      <Graph bind:this={graph} {branches} {color} {circular} {openFolder} onSelect={selectUrl}/>
      <section bind:this={radial} class="architecture-radial panel" aria-label={t(mode === 'radial' ? 'Radial crawl' : 'Sunburst')} hidden={!circular}>
        {#if circular && nodes.size}
          {#key nodes}<Sunburst {color} nodes={[...nodes.values()]} matches={data.matches} {selectBranch} {crawl}/>{/key}
        {/if}
      </section>
    </div>
    <Inspector bind:this={inspector} {context} {data} {nodes} node={nodes.get(selectedUrl)} {branchUrls} {focusedUrl}
      {observedDistances} hash={renderedHash ?? scopeHash} {crawl} {start} {changeRoot} {explore} {selectUrl}/>
  </div>
  <section class="panel architecture-results" aria-labelledby="architecture-urls-title" hidden={!hasNodes || !!error} aria-busy={loading || undefined}>
    <h3 id="architecture-urls-title" tabindex="-1" bind:this={heading}>{t('URLs in this view')}</h3>
    <div class="row">
      {#if folder}
        <bdi dir="ltr">{folder.slice(7)}</bdi>
        <button type="button" disabled={pending} onclick={() => openFolder('')}>{t('All folders')}</button>
      {/if}
      <small>{branchUrls && !folder ? t('{count} in this window', {count: quantity(rows.length)}) : progress}</small>
      <nav class="architecture-actions" aria-label={t('Architecture pages')} hidden={lens || rows.length < nodes.size || !data || data.matches <= pageSize}>
        <button type="button" disabled={pending || offset === 0} onclick={() => changePage(-1)}>{t('Previous URLs')}</button>
        <button type="button" disabled={pending || !data || offset + pageSize >= data.matches} onclick={() => changePage(1)}>{t('Next URLs')}</button>
      </nav>
    </div>
    <div>
      {#if lens}<button type="button" onclick={refreshView}>{t('Browse all matching URLs')}</button>{/if}
      <DataTable label={t('Recorded URL evidence')} columns={['URL', depthLabel, t('HTTP status'), t('Indexability'), t('URLs linking in'), t('Link score')]}>
        {#each rows as node (node.url)}
          <tr>
            <td>
              <button type="button" class="architecture-result-url" dir="ltr" aria-pressed={selectedUrl === node.url}
                data-architecture-url={node.url} onclick={() => selectUrl(node.url, true)}>{address(node)}</button>
            </td>
            <td>{quantity(distance ? node.linkDistance : node.depth)}</td><td>{status(node)}</td>
            <td>{indexabilityNames[node.indexability] ?? t('Unavailable')}</td>
            <td>{data.coverage.graphAvailable ? quantity(node.inlinkCount) : t('Unavailable')}</td><td>{quantity(node.linkScore)}</td>
          </tr>
        {/each}
      </DataTable>
    </div>
  </section>
</div>
