<script>
  import { flushSync, onMount } from 'svelte';
  import { isolateLtr, t } from '../../../workbench/locale.js';
  import { architectureDepth, architectureLayout, clamp, depthLabel, drawEdge, height,
    nodeEvidence, mapLabel, scoreNumber, width } from '../../../workbench/architecture-graph.js';

  import { quantity } from './model.js';
  import { band } from './colors.js';

  let { branches, color, circular, openFolder, onSelect } = $props();
  let canvas, edgeSample, activeSample, brokenSample, viewport, world, layer;
  const minZoom = .16, maxZoom = 1.65;
  let floor = $state(minZoom);
  let nodes = $state.raw([]);
  const tree = $derived(route === 'crawl' || route === 'directory' || route === 'directory-map');
  let graph = $state.raw(architectureLayout('hierarchy', [], [], null));
  let connections = [];
  let route = $state('hierarchy');
  let anchor = null;
  let selection = $state(null);
  let tabStop = $state(null);
  let scale = $state(1);
  let autoFit = true;
  let pending = null;
  let drag = null;
  const nodeButtons = new Map();

  function paint() {
    pending = null;
    const context = canvas.getContext('2d');
    const { clientWidth, clientHeight, scrollLeft, scrollTop } = viewport;
    if (!context || !clientWidth || !clientHeight) return;
    const ratio = Math.min(2, window.devicePixelRatio || 1);
    const rasterWidth = Math.round(clientWidth * ratio);
    const rasterHeight = Math.round(clientHeight * ratio);
    if (canvas.width !== rasterWidth || canvas.height !== rasterHeight) {
      canvas.width = rasterWidth;
      canvas.height = rasterHeight;
      canvas.style.width = `${clientWidth}px`;
      canvas.style.height = `${clientHeight}px`;
    }
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, clientWidth, clientHeight);
    context.translate(-scrollLeft, -scrollTop);
    context.scale(scale, scale);
    const ordinary = getComputedStyle(edgeSample).color;
    const selected = getComputedStyle(activeSample).color;
    const broken = getComputedStyle(brokenSample).color;
    for (const entry of connections) {
      if (entry.source.x * scale + width * scale + 170 * scale < scrollLeft
        && entry.target.x * scale + width * scale + 170 * scale < scrollLeft) continue;
      if (entry.source.x * scale - 170 * scale > scrollLeft + clientWidth
        && entry.target.x * scale - 170 * scale > scrollLeft + clientWidth) continue;
      if (Math.max(entry.source.y, entry.target.y) * scale + (height + 32) * scale < scrollTop
        || (Math.min(entry.source.y, entry.target.y) - 32) * scale > scrollTop + clientHeight) continue;
      const active = entry.edge.sourceUrl === selection || entry.edge.targetUrl === selection;
      const color = entry.broken ? broken : active ? selected : ordinary;
      context.globalAlpha = active || entry.broken || !selection ? 1 : .35;
      drawEdge(context, entry.source, entry.target, entry.edge, color, active, entry.reciprocated);
    }
  }

  function queuePaint() {
    if (pending === null) pending = window.requestAnimationFrame(paint);
  }

  const fitScale = () => Math.min(1, viewport.clientWidth / graph.width, viewport.clientHeight / graph.height);
  const zoomFloor = () => Math.min(minZoom, fitScale() || minZoom);

  function setWorldSize() {
    // Clip the transformed layer to the scaled scrollable area at lower zoom levels.
    world.style.width = `${Math.ceil(graph.width * scale)}px`;
    world.style.height = `${Math.ceil(graph.height * scale)}px`;
    viewport.style.setProperty('--architecture-map-content-height', world.style.height);
    layer.style.width = `${graph.width}px`;
    layer.style.height = `${graph.height}px`;
    layer.style.transform = `scale(${scale})`;
    floor = zoomFloor();
    queuePaint();
  }

  function setZoom(next, x = viewport.clientWidth / 2, y = viewport.clientHeight / 2) {
    autoFit = false;
    const original = scale;
    const pointX = (viewport.scrollLeft + x) / original;
    const pointY = (viewport.scrollTop + y) / original;
    scale = clamp(next, zoomFloor(), maxZoom);
    setWorldSize();
    viewport.scrollLeft = pointX * scale - x;
    viewport.scrollTop = pointY * scale - y;
  }

  function reveal(url, center = false) {
    const point = graph.points.get(url);
    if (!point) return;
    const x = point.x * scale;
    const y = point.y * scale;
    if (center) {
      viewport.scrollLeft = x + width * scale / 2 - viewport.clientWidth / 2;
      viewport.scrollTop = y + height * scale / 2 - viewport.clientHeight / 2;
    } else {
      if (x < viewport.scrollLeft + 6) viewport.scrollLeft = x - 6;
      if (y < viewport.scrollTop + 6) viewport.scrollTop = y - 6;
      if (x + width * scale > viewport.scrollLeft + viewport.clientWidth - 6) {
        viewport.scrollLeft = x + width * scale - viewport.clientWidth + 6;
      }
      if (y + height * scale > viewport.scrollTop + viewport.clientHeight - 6) {
        viewport.scrollTop = y + height * scale - viewport.clientHeight + 6;
      }
    }
    queuePaint();
  }

  function focusNode(url) {
    const button = nodeButtons.get(url);
    if (!button) return;
    tabStop = url;
    button.focus({ preventScroll: true });
    reveal(url);
  }

  export function select(url, { focus = false, scroll = false } = {}) {
    selection = url;
    if (nodeButtons.has(url)) tabStop = url;
    if (focus) focusNode(url);
    else if (scroll) reveal(url);
    queuePaint();
  }

  export function update({ mode, nodes: nextNodes, edges, focusUrl, selectedUrl }) {
    const oldFocus = layer.contains(document.activeElement) ? document.activeElement.dataset.architectureUrl : null;
    const recenter = mode !== route || (mode === 'network' && focusUrl !== anchor);
    if (autoFit && graph.branches && mode !== route) scale = 1;
    nodes = nextNodes;
    route = mode;
    anchor = focusUrl;
    graph = architectureLayout(mode, nodes, edges, focusUrl);
    edges = graph.edges ?? edges;
    const edgeKeys = new Set(edges.map((edge) => JSON.stringify([edge.sourceUrl, edge.targetUrl])));
    connections = [];
    for (const edge of edges) {
      const source = graph.points.get(edge.sourceUrl);
      const target = graph.points.get(edge.targetUrl);
      if (source && target) {
        const reciprocated = source !== target && edgeKeys.has(JSON.stringify([edge.targetUrl, edge.sourceUrl]));
        connections.push({ edge, source, target, reciprocated, broken: edge.broken === true });
      }
    }

    flushSync();
    if (!nodeButtons.has(tabStop) || recenter) tabStop = nodeButtons.has(focusUrl) ? focusUrl : nodes[0]?.url;
    select(selectedUrl);
    setWorldSize();
    if (graph.branches && autoFit && nodes.length && viewport.clientWidth) {
      // Frame the selected URL and its parent. Fit remains available for the whole map.
      const parent = graph.edges.find(edge => edge.targetUrl === selectedUrl).sourceUrl;
      const a = graph.points.get(parent), b = graph.points.get(selectedUrl);
      scale = Math.min(1, viewport.clientWidth / (Math.abs(a.x - b.x) + width + 24),
        viewport.clientHeight / (Math.abs(a.y - b.y) + height + 24));
      setWorldSize();
      reveal(selectedUrl, true);
      reveal(parent);
    } else if (graph.branches) reveal(selectedUrl, true);
    else if (recenter && mode === 'network') reveal(focusUrl, true);
    else if (recenter) viewport.scrollTo(0, 0);
    if (oldFocus) focusNode(nodeButtons.has(oldFocus) ? oldFocus : tabStop);
  }

  function nearest(url, key) {
    const origin = graph.points.get(url);
    let distance = Infinity;
    let neighbour = null;
    const horizontal = key === 'ArrowRight' || key === 'ArrowLeft';
    const direction = key === 'ArrowRight' || key === 'ArrowDown' ? 1 : -1;
    for (const [candidate, point] of graph.points) {
      if (!nodeButtons.has(candidate)) continue;
      const dx = point.x - origin.x;
      const dy = point.y - origin.y;
      const delta = (horizontal ? dx : dy) * direction;
      if (delta <= 0) continue;
      const next = delta + 2.8 * Math.abs(horizontal ? dy : dx);
      if (next < distance) {
        distance = next;
        neighbour = candidate;
      }
    }
    return neighbour;
  }

  onMount(() => {
    viewport.addEventListener('wheel', (event) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      const { left, top } = viewport.getBoundingClientRect();
      setZoom(scale * (event.deltaY < 0 ? 1.12 : 1 / 1.12), event.clientX - left, event.clientY - top);
    }, { passive: false });

    viewport.addEventListener('pointerdown', (event) => {
      if (event.pointerType !== 'mouse' || event.button !== 0 || event.target.closest('button')) return;
      if (event.target === viewport && (event.offsetX >= viewport.clientWidth || event.offsetY >= viewport.clientHeight)) return;
      viewport.setPointerCapture(event.pointerId);
      drag = { id: event.pointerId, x: event.clientX, y: event.clientY, left: viewport.scrollLeft, top: viewport.scrollTop };
      viewport.classList.add('is-panning');
    });
    viewport.addEventListener('pointermove', (event) => {
      if (drag?.id !== event.pointerId) return;
      viewport.scrollLeft = drag.left - (event.clientX - drag.x);
      viewport.scrollTop = drag.top - (event.clientY - drag.y);
    });
    viewport.addEventListener('lostpointercapture', () => {
      drag = null;
      viewport.classList.remove('is-panning');
    });
    viewport.addEventListener('keydown', (event) => {
      const key = event.key;
      const url = event.target.dataset.architectureUrl;
      if (event.altKey || event.ctrlKey || event.metaKey || !url || !key.startsWith('Arrow')) return;
      const next = nearest(url, key);
      if (next) {
        event.preventDefault();
        focusNode(next);
      }
    });
    const resize = new ResizeObserver(queuePaint);
    resize.observe(viewport);
    const theme = new MutationObserver(queuePaint);
    theme.observe(document.documentElement, { attributeFilter: ['data-theme'] });
    const systemTheme = window.matchMedia('(prefers-color-scheme: dark)');
    systemTheme.addEventListener('change', queuePaint);
    return () => {
      resize.disconnect();
      theme.disconnect();
      systemTheme.removeEventListener('change', queuePaint);
      if (pending !== null) window.cancelAnimationFrame(pending);
    };
  });
</script>

<div class="architecture-map panel" hidden={circular || !nodes.length}>
  <div class="architecture-map-toolbar">
    <div class="architecture-map-legend" role="group" aria-label={t(graph.branches ? 'Folder hierarchy' : 'Link legend')}>
      {#if tree}
        <span class="architecture-link-marker">{t(graph.branches ? 'Contains' : route === 'crawl' ? 'Parent to child' : 'Folder hierarchy')}</span>
      {:else}
        <span class="architecture-link-marker">{t('Followed link')}</span>
        <span class="architecture-link-marker is-dashed">{t('Nofollow only')}</span>
        <span class="architecture-link-marker is-broken">{t('Broken destination')}</span>
      {/if}
      {#if nodes.some(node => Number.isFinite(node.linkScore))}<span>{t('Internal link score / 100')}</span>{/if}
    </div>
    <div class="architecture-map-zoom" role="group" aria-label={t('Map zoom controls')}>
      <button type="button" aria-label={t('Zoom out')} disabled={scale <= floor} onclick={() => setZoom(scale / 1.25)}>−</button>
      <output class="architecture-map-scale" aria-label={t('Map zoom')} aria-live="off">{quantity(Math.round(scale * 100))}%</output>
      <button type="button" aria-label={t('Zoom in')} disabled={scale >= maxZoom} onclick={() => setZoom(scale * 1.25)}>+</button>
      <button type="button" aria-label={t('Fit map to view')} onclick={() => { setZoom(fitScale(), 0, 0); viewport.scrollTo(0, 0); }}>{t('Fit')}</button>
    </div>
  </div>
  <p class="sr-only" id="architecture-map-help">{t(tree
    ? 'Arrows point to children. Use arrow keys to select a URL and Enter to inspect it.'
    : 'Arrows point to link destinations. Use arrow keys from a URL to move focus and Enter to inspect it.')}</p>
  <div class="architecture-map-frame">
    <canvas bind:this={canvas} class="architecture-edges" aria-hidden="true"></canvas>
    <span bind:this={edgeSample} class="architecture-edge-ink" aria-hidden="true"></span>
    <span bind:this={activeSample} class="architecture-edge-active" aria-hidden="true"></span>
    <span bind:this={brokenSample} class="architecture-edge-broken" aria-hidden="true"></span>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (the map scrolls with the keyboard independently of node navigation) -->
    <section bind:this={viewport} class="architecture-map-viewport" dir="ltr" aria-label={t('Site architecture map')}
      aria-describedby="architecture-map-help" onscroll={queuePaint} tabindex="0">
      <div bind:this={world} class="architecture-map-world">
        <div bind:this={layer} class={['architecture-map-layer', { compact: scale < .75 }]}>
          {#each graph.lanes as lane}
            <span class="architecture-map-lane" dir="auto" aria-hidden="true" style:left={lane.x+'px'} style:top={lane.y+'px'} style:width={lane.width+'px'}>{lane.label}</span>
          {/each}
          {#each graph.branches ?? [] as [id, branch] (id)}
            {const point = $derived(graph.points.get(id))}
            {const total = $derived(branches?.get(id)?.urls.length)}
            <button type="button" class="architecture-folder" title={id.slice(7)}
              style:left={point.x+'px'} style:top={point.y+'px'} tabindex="-1" onclick={() => openFolder(id)}>
              <span class="architecture-node-path">{branch.label}</span>
              <span class="architecture-node-evidence" dir="auto">{t('Virtual folder')} · <bdi dir="ltr">{quantity(branch.urls.length)}{#if total > branch.urls.length} / {quantity(total)}{/if}</bdi></span>
            </button>
          {/each}
          {#each nodes as node, index (node.url)}
            {const point = $derived(graph.points.get(node.url))}
            {const mark = $derived(band(color, node))}
            {const evidence = $derived(mark ? { text: mark[0] } : nodeEvidence(node, true))}
            {const displayed = $derived(mapLabel(node))}
            {const score = $derived(Number.isFinite(node.linkScore) ? `${scoreNumber.format(node.linkScore)}/${quantity(100)}` : null)}
            <button type="button" class={['architecture-map-node', { colored: !!mark }]} data-architecture-url={node.url} data-tone={evidence.tone} style:--mark={mark?.[1]}
              style:left={point.x+'px'} style:top={point.y+'px'} title={displayed} aria-pressed={node.url === selection}
              tabindex={node.url === tabStop ? 0 : -1} onclick={() => { select(node.url); onSelect(node.url); }}
              {@attach button => { const url = node.url; nodeButtons.set(url, button); return () => nodeButtons.delete(url); }}
              aria-describedby={'map-description-' + index}>
              <span hidden id={'map-description-' + index}>{t('Inspect {url}, {evidence}, {depth}', { url: isolateLtr(displayed), evidence: evidence.text,
                depth: depthLabel(architectureDepth(node), Object.hasOwn(node, 'linkDistance')) })}</span>
              <span class="architecture-node-path">{mapLabel(node, true)}</span>
              <span class="architecture-node-evidence" dir="auto">
                <span title={evidence.text}>{evidence.text.includes(' · ') ? evidence.text.replace(/^HTTP /, '') : evidence.text}</span>
                {#if score}<small dir="ltr" class="architecture-node-strength" title={t('Internal link score ') + score}>
                  <span class="sr-only">{t('Internal link score ')}</span>{score}</small>{/if}
              </span>
            </button>
          {/each}
        </div>
      </div>
    </section>
  </div>
</div>
