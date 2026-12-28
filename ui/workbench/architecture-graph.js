import { isolateLtr, t } from './locale.js';
import { el } from './core.js';

const width = 186;
const height = 68;
const spacing = 86;
const column = 226;
const rowsPerColumn = 8;
const margin = 22;
const header = 52;
const minZoom = .16;
const maxZoom = 1.65;
const indexabilityIssues = {
  noindex: 'Noindex', 'canonical-elsewhere': 'Canonical elsewhere', 'robots-blocked': 'Robots blocked',
  redirect: 'Redirect', 'redirect-loop': 'Redirect loop', 'non-html': 'Non-HTML',
};
const scoreNumber = new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 });

const clamp = (number, low, high) => Math.min(high, Math.max(low, number));
const percentage = (scale) => `${Math.round(scale * 100)}%`;

function depthLabel(depth, observed) {
  if (!observed) return Number.isInteger(depth) ? t('Recorded crawl depth {depth}', { depth }) : t('Unknown recorded crawl depth');
  if (depth === 0) return t('Starting URL');
  return Number.isInteger(depth) ? t(depth === 1 ? '{count} click' : '{count} clicks', { count: depth }) : t('Unknown link distance');
}

const architectureDepth = (node) => Object.hasOwn(node, 'linkDistance') ? node.linkDistance : node.depth;

function pathLabel(url) {
  try {
    const address = new URL(url);
    const segments = address.pathname.split('/').filter(Boolean);
    const path = segments.length > 1 && address.pathname.length > 24 ? `…/${segments.at(-1)}` : address.pathname;
    return path + address.search + address.hash;
  } catch {
    return url;
  }
}

function nodeEvidence(node, localized = false) {
  const label = value => localized ? t(value) : value;
  const { status, finalStatus, indexability, measurement, orphanCandidate, brokenOutlinkCount, inlinkCount } = node;
  const code = Number.isInteger(status) ? status : finalStatus;
  const result = Number.isInteger(finalStatus) ? finalStatus : code;
  const codes = result !== code ? `${code} → ${result}` : String(code);
  const http = Number.isInteger(code)
    ? 'HTTP ' + (localized ? isolateLtr(codes) : codes) : '';
  if (Number.isInteger(result) && result >= 400) return { text: http, tone: 'danger' };
  if (Number.isInteger(node.brokenLinkStatus)) {
    const status = node.brokenLinkStatus;
    return { text: localized ? t('Link check {status}', { status }) : `Link check ${status}`, tone: 'danger' };
  }
  if (orphanCandidate) return { text: label('Orphan candidate'), tone: 'warning' };
  if (brokenOutlinkCount > 0) return { text: label('Links to errors'), tone: 'warning' };
  if (measurement && measurement !== 'measured') return { text: label('Unmeasured'), tone: 'muted' };
  const prefix = http ? http + ' · ' : '';
  if (indexability === 'indexable') return { text: prefix + label('Indexable'), tone: 'ok' };
  const issue = Object.hasOwn(indexabilityIssues, indexability) ? indexabilityIssues[indexability] : null;
  if (issue) return { text: prefix + label(issue), tone: 'warning' };
  if (Number.isInteger(inlinkCount)) {
    const links = localized ? t('{count} inlinks', { count: inlinkCount }) : `${inlinkCount} inlinks`;
    return { text: prefix + links, tone: 'muted' };
  }
  return { text: http || label('No measurement'), tone: 'muted' };
}

function addLane(layout, label, nodes, start, options = {}) {
  const columns = Math.max(1, Math.ceil(nodes.length / rowsPerColumn));
  const { alignEnd = false, offset = 0 } = options;
  if (!nodes.length) return 0;
  layout.lanes.push({ x: start, y: offset + 15, width: columns * column - (column - width), label });
  for (const [index, node] of nodes.entries()) {
    const unaligned = Math.floor(index / rowsPerColumn);
    const laneColumn = alignEnd ? columns - 1 - unaligned : unaligned;
    layout.points.set(node.url, { x: start + laneColumn * column, y: offset + header + (index % rowsPerColumn) * spacing });
  }
  return columns * column;
}

// Build a forest from this window only. Directory labels are virtual, never URLs.
function folders(address) {
  return address.pathname.split('/').slice(1, -1).filter(Boolean).slice(0, 6);
}

// Only aggregate the bounded API window. Every URL ends in exactly one leaf.
// Project the bounded window only. Original depths and discovery evidence never change.
export function discoveryWindow(nodes, edges, start) {
  const view = new Map(nodes.map(node => [node.url, { ...node }]));
  if (view.has(start)) {
    const queue = [start];
    view.get(start).pathSource = t('Selected root');
    for (const url of queue) {
      for (const edge of edges) {
        const child = view.get(edge.targetUrl);
        if (!child || child.pathSource || edge.sourceUrl !== url || !edge.followed) continue;
        child.pathSource = t('Followed link');
        child.pathParent = url;
        queue.push(child.url);
      }
    }
    for (const node of view.values()) node.pathSource ??= t('No visible path · reachability unknown');
  } else {
    for (const node of view.values()) {
      const first = node.firstDiscovery;
      const source = first?.source;
      const parent = first?.parent;
      node.pathSource = ({ entry: t('Start URL'), sitemap: t('Sitemap'), import: t('Imported seed') })[source]
        ?? t(source) ?? t('Discovery not recorded');
      if (first?.outsideWindow || (parent && !view.has(parent))) node.pathSource += ' · ' + t('parent outside view');
      else if (parent) {
        let ancestor = view.get(parent);
        while (ancestor?.pathParent) ancestor = view.get(ancestor.pathParent);
        if (ancestor === node) node.pathSource += ' · ' + t('cycle omitted');
        else node.pathParent = parent;
      } else if (source && !['entry','sitemap','import'].includes(source)) node.pathSource += ' · ' + t('unknown parent');
    }
  }
  return view;
}

export function directoryWindow(nodes) {
  const branch = (label, parent) => ({ label, parent, children: new Map(), urls: [] });
  const root = branch('All folders');
  const hosts = new Set(nodes.map(node => new URL(node.url).origin));
  for (const { url } of nodes) {
    const address = new URL(url);
    const path = folders(address).map(name => name + '/');
    if (hosts.size > 1) path.unshift(address.origin);
    let current = root;
    current.urls.push(url);
    for (const name of [...path, 'Pages here']) {
      if (!current.children.has(name)) current.children.set(name, branch(name, current));
      current = current.children.get(name);
      current.urls.push(url);
    }
  }
  return root;
}

export function crawlBranches(nodes) {
  const root = { label: t('Discovery roots'), children: new Map(), urls: [] };
  const parts = new Map(nodes.map(node => [node.url, {
    label: (node.displayUrl || node.url) + ' · ' + node.pathSource, children: new Map(), urls: [],
  }]));
  for (const { url, pathParent } of nodes) {
    const part = parts.get(url);
    part.parent = parts.get(pathParent) ?? root;
    part.parent.children.set(url, part);
  }
  for (const [url, part] of parts) {
    for (let at = part; at; at = at.parent) at.urls.push(url);
    if (part.children.size) part.children.set('self', {
      label: t('This URL'), children: new Map(), urls: [url], parent: part,
    });
  }
  return root;
}

function svgNode(name, attributes, text) {
  const node = document.createElementNS('http://www.w3.org/2000/svg', name);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value);
  if (text != null) node.textContent = text;
  return node;
}

export function sunburst(host, data, selectBranch, crawl = false) {
  const root = crawl ? crawlBranches(data.nodes) : directoryWindow(data.nodes);
  const control = (label, onclick) => el('button', { type: 'button', onclick }, label);
  const colors = ['#136e75', '#6359aa', '#b25c26', '#3067ad', '#947228', '#387644'];
  function show(scope, focus = false) {
    const count = scope.urls.length;
    const crumbs = [];
    for (let part = scope; part; part = part.parent) crumbs.unshift(part);
    const trail = el('nav', { class: 'architecture-actions', 'aria-label': t('Sunburst path') },
      control(t('Reset'), () => show(root, true)), crumbs.map(part => part === scope
        ? el('strong', { 'aria-current': 'location', dir: 'auto' }, part.label)
        : control(el('bdi', {}, part.label), () => show(part, true))));
    const chart = svgNode('svg', { viewBox: '-205 -205 410 410', 'aria-hidden': 'true' });
    const list = el('div', { class: 'sunburst-list', role: 'group', 'aria-label': crawl ? t('Discovery branches') : t('Directory sizes') });
    const point = (angle, radius) => [Math.sin(angle) * radius, -Math.cos(angle) * radius].join(' ');
    const share = part => `${part.urls.length} · ${(100 * part.urls.length / count).toFixed(1)}%`;
    const describe = part => part.label + ' · ' + share(part);
    function draw(part, start, depth, color) {
      let angle = start;
      let index = 0;
      for (const child of part.children.values()) {
        const span = 2 * Math.PI * child.urls.length / count;
        const end = angle + Math.min(span, 2 * Math.PI - .00001);
        const outer = 90 + depth * 36;
        const inner = outer - 35;
        const arc = radius => `A ${radius} ${radius} 0 ${Number(span > Math.PI)}`;
        const fill = color ?? colors[index++ % colors.length];
        const d = `M ${point(angle, inner)} L ${point(angle, outer)} ${arc(outer)} 1 ${point(end, outer)}
          L ${point(end, inner)} ${arc(inner)} 0 ${point(angle, inner)} Z`;
        const path = svgNode('path', { d, fill, 'fill-opacity': 1 - depth * .13, stroke: '#fff', 'stroke-width': 1 });
        path.append(svgNode('title', {}, describe(child)));
        const enter = () => show(child, true);
        path.addEventListener('click', enter);
        chart.append(path);
        if (!depth) {
          const row = control([el('bdi', {}, child.label), ' · ', el('bdi', { dir: 'ltr' }, share(child))], enter);
          row.dataset.folder = child.label;
          row.style.setProperty('--swatch', fill);
          list.append(row);
        }
        if (depth < 3) draw(child, angle, depth + 1, fill);
        angle += span;
      }
    }
    if (scope.children.size) draw(scope, 0, 0);
    else {
      const ring = svgNode('circle', { r: 82, stroke: colors[0], 'stroke-width': 35, fill: 'none' });
      ring.append(svgNode('title', {}, describe(scope)));
      chart.append(ring);
      list.append(el('p', {}, t('Matching URLs are listed in the table.')));
    }
    chart.append(svgNode('text', { 'text-anchor': 'middle', y: 6, fill: 'currentColor' }, count + (count === 1 ? ' URL' : t(' URLs'))));
    const heading = el('h3', { tabindex: '-1', class: 'sr-only' }, crumbs.map(c => c.label).join(' › '));
    const browse = control(t('Browse matching URLs'), () => selectBranch(scope.urls, true));
    host.replaceChildren(trail, heading,
      el('p', { class: 'architecture-note' }, t('{count} URLs in scope. Showing {shown} of {total} filtered URLs. Angles show the share of this scope. Up to four rings at once.', {count, shown:root.urls.length, total:data.matches}) + ' ' + (crawl ? t('Each ring adds one discovery step. This URL counts the parent itself. Select a branch for deeper steps.') : t('Paths deeper than six folders are grouped at level six.'))),
      el('div', { class: 'sunburst-layout' }, chart, list), browse);
    selectBranch(scope.urls, false);
    if (focus) heading.focus();
  }
  show(root);
}

function treeLayout(layout, nodes, directory) {
  const parent = new Map();
  const labels = new Map();
  const byUrl = new Map(nodes.map((n) => [n.url, n]));
  if (directory) {
    for (const { url } of nodes) {
      const address = new URL(url);
      const parts = folders(address);
      let folder = address.origin + '/';
      labels.set(folder, address.host);
      for (const part of parts) {
        const child = folder + part + '/';
        labels.set(child, part + '/');
        parent.set('folder:' + child, { sourceUrl: 'folder:' + folder, targetUrl: 'folder:' + child });
        folder = child;
      }
      parent.set(url, { sourceUrl: 'folder:' + folder, targetUrl: url });
    }
  } else {
    for (const { url, pathParent } of nodes) {
      if (byUrl.has(pathParent)) parent.set(url, { sourceUrl: pathParent, targetUrl: url });
    }
  }
  const children = new Map();
  for (const { sourceUrl, targetUrl } of parent.values()) {
    if (!children.has(sourceUrl)) children.set(sourceUrl, []);
    children.get(sourceUrl).push(targetUrl);
  }
  let row = 0;
  function place(id, level) {
    const start = row;
    const branch = children.get(id) ?? [];
    for (const child of branch) place(child, level + 1);
    if (!branch.length) row++;
    const x = margin + level * column;
    const y = header + (start + row - 1) * spacing / 2;
    layout.points.set(id, { x, y });
    if (!byUrl.has(id)) layout.lanes.push({ x, y: y + 18, width, label: labels.get(id.slice(7)) });
  }
  for (const key of labels.keys()) if (!parent.has('folder:' + key)) place('folder:' + key, 0);
  for (const { url } of nodes) if (!parent.has(url)) place(url, 0);
  layout.edges = [...parent.values()];
}

// Deterministic spring relaxation in card units. Snap to free cells to prevent overlapping controls.
function forceLayout(layout, nodes, edges) {
  const points = nodes.map(({ url }, i) => ({
    url, x: Math.cos(i * 2.4) * Math.sqrt(i), y: Math.sin(i * 2.4) * Math.sqrt(i),
  }));
  const index = new Map(points.map((p) => [p.url, p]));
  const springs = edges.map((e) => [index.get(e.sourceUrl), index.get(e.targetUrl)]);
  function move(a, b, spring) {
    const dx = a.x - b.x, dy = a.y - b.y;
    const d = Math.max(.1, Math.hypot(dx, dy));
    const k = spring ? (1.3 - d) * .06 / d : .085 / (d * d);
    a.x += dx * k; a.y += dy * k;
    b.x -= dx * k; b.y -= dy * k;
  }
  for (let step = 0; step < 48; step++) {
    for (const [i, a] of points.entries()) {
      a.x *= .976; a.y *= .976;
      for (let j = 0; j < i; j++) move(a, points[j], false);
    }
    for (const [a, b] of springs) if (a && b) move(a, b, true);
  }
  const left = Math.min(...points.map((p) => p.x));
  const top = Math.min(...points.map((p) => p.y));
  const used = new Set();
  for (const p of points) {
    const x = Math.round(p.x - left);
    let y = Math.round(p.y - top);
    while (used.has(x + ',' + y)) y++;
    used.add(x + ',' + y);
    layout.points.set(p.url, { x: margin + x * column, y: margin + y * spacing });
  }
}

// In hierarchy mode, group by observed distance or the scheduling depth of an older report.
export function architectureLayout(mode, nodes, edges, focusUrl) {
  const layout = { points: new Map(), lanes: [] };
  if (mode === 'force') forceLayout(layout, nodes, edges);
  else if (mode === 'crawl' || mode === 'directory') treeLayout(layout, nodes, mode === 'directory');
  else if (mode === 'network' && nodes.some((node) => node.url === focusUrl)) {
    const incoming = new Set();
    const outgoing = new Set();
    for (const edge of edges) {
      if (edge.targetUrl === focusUrl) incoming.add(edge.sourceUrl);
      if (edge.sourceUrl === focusUrl) outgoing.add(edge.targetUrl);
    }
    const left = [];
    const reciprocal = [];
    const right = [];
    const other = [];
    for (const node of nodes) {
      if (node.url === focusUrl) continue;
      if (incoming.has(node.url) && outgoing.has(node.url)) reciprocal.push(node);
      else if (incoming.has(node.url)) left.push(node);
      else if (outgoing.has(node.url)) right.push(node);
      else other.push(node);
    }
    const leftWidth = addLane(layout, 'Links to the selected URL', left, margin, { alignEnd: true });
    const bothWidth = addLane(layout, 'Links in both directions', reciprocal, margin + leftWidth, { alignEnd: true });
    const x = margin + Math.max(column, leftWidth + bothWidth);
    const rows = Math.min(rowsPerColumn, Math.max(left.length, reciprocal.length, right.length));
    const y = header + Math.max(1, Math.floor((rows - 1) / 2)) * spacing;
    layout.lanes.push({ x, y: y - 34, width, label: 'Selected URL' });
    layout.points.set(focusUrl, { x, y });
    addLane(layout, 'Links from the selected URL', right, x + column);
    addLane(layout, 'Other matching URLs', other, margin, { offset: header + Math.max(2, rows) * spacing });
  } else {
    const observed = nodes.some((node) => Object.hasOwn(node, 'linkDistance'));
    const groups = new Map();
    for (const node of nodes) {
      const value = architectureDepth(node);
      const depth = Number.isInteger(value) ? value : Infinity;
      if (!groups.has(depth)) groups.set(depth, []);
      groups.get(depth).push(node);
    }
    let start = margin;
    for (const depth of [...groups.keys()].sort((first, second) => first - second)) {
      start += addLane(layout, depthLabel(depth, observed), groups.get(depth), start);
    }
  }
  const last = [...layout.points.values()];
  layout.width = Math.max(width + margin * 2, ...last.map(({ x }) => x + width + margin));
  layout.height = Math.max(188, ...last.map(({ y }) => y + height + margin));
  return layout;
}

function curve(source, target, reciprocated) {
  const yHalf = height / 2;
  const shift = reciprocated ? 10 : 0;
  const forward = target.x >= source.x;
  const same = target.x === source.x;
  const start = { x: source.x + (forward ? width : 0), y: source.y + yHalf + shift };
  const end = { x: target.x + (same || !forward ? width : 0), y: target.y + yHalf - shift };
  const bend = clamp(Math.abs(end.x - start.x) * .42, 17, 146);
  const from = { x: start.x + (forward ? bend : -bend), y: start.y };
  const to = { x: end.x + (same || !forward ? bend : -bend), y: end.y };
  if (source === target) {
    start.y -= 16;
    end.y += 16;
    from.y -= 29;
    to.y += 29;
  }
  return { start, end, from, to };
}

function drawEdge(context, source, target, type, color, selected, reciprocated) {
  const { start, end, from, to } = curve(source, target, reciprocated);
  context.strokeStyle = context.fillStyle = color;
  context.lineWidth = (selected ? 1.75 : 1.1) + Math.min(.95, Math.log2(Math.max(1, type.followed ?? 0)) * .2);
  context.setLineDash(type.followed === 0 ? [4, 4] : []);
  context.beginPath();
  context.moveTo(start.x, start.y);
  context.bezierCurveTo(from.x, from.y, to.x, to.y, end.x, end.y);
  context.stroke();
  const angle = Math.atan2(end.y - to.y, end.x - to.x);
  const arrow = selected ? 7 : 6;
  context.beginPath();
  context.moveTo(end.x, end.y);
  context.lineTo(end.x - arrow * Math.cos(angle - .51), end.y - arrow * Math.sin(angle - .51));
  context.lineTo(end.x - arrow * Math.cos(angle + .51), end.y - arrow * Math.sin(angle + .51));
  context.fill();
}

export function createArchitectureGraph({ onSelect }) {
  const canvas = el('canvas', { class: 'architecture-edges', 'aria-hidden': 'true' });
  const edgeSample = el('span', { class: 'architecture-edge-ink', 'aria-hidden': 'true' });
  const activeSample = el('span', { class: 'architecture-edge-active', 'aria-hidden': 'true' });
  const brokenSample = el('span', { class: 'architecture-edge-broken', 'aria-hidden': 'true' });
  const layer = el('div', { class: 'architecture-map-layer' });
  const world = el('div', { class: 'architecture-map-world' }, layer);
  const viewport = el('div', { class: 'architecture-map-viewport', dir: 'ltr', role: 'region', 'aria-label': t('Site architecture map'),
    'aria-describedby': 'architecture-map-help', tabindex: 0 }, world);
  const frame = el('div', { class: 'architecture-map-frame' }, canvas, edgeSample, activeSample, brokenSample, viewport);
  const zoomIn = el('button', { type: 'button', 'aria-label': t('Zoom in') }, '+');
  const zoomOut = el('button', { type: 'button', 'aria-label': t('Zoom out') }, '−');
  const fit = el('button', { type: 'button', 'aria-label': t('Fit map to view') }, t('Fit'));
  const size = el('output', { class: 'architecture-map-scale', 'aria-label': t('Map zoom'), 'aria-live': 'off' }, '100%');
  const scoreKey = el('span', {}, t('Internal link score / 100'));
  const relation = el('span', { class: 'architecture-link-marker' });
  const element = el('div', { class: 'architecture-map panel' },
    el('div', { class: 'architecture-map-toolbar' },
      el('div', { class: 'architecture-map-legend', role: 'group', 'aria-label': t('Link legend') },
        el('span', { class: 'architecture-link-marker' }, t('Followed link')),
        el('span', { class: 'architecture-link-marker is-dashed' }, t('Nofollow only')),
        el('span', { class: 'architecture-link-marker is-broken' }, t('Broken destination')), relation, scoreKey),
      el('div', { class: 'architecture-map-zoom', role: 'group', 'aria-label': t('Map zoom controls') }, zoomOut, size, zoomIn, fit)),
    el('p', { class: 'sr-only', id: 'architecture-map-help' }, t('Arrows point to link destinations. Use arrow keys from a URL to move focus and Enter to inspect it.')),
    frame);

  const context = canvas.getContext('2d');
  let graph = architectureLayout('hierarchy', [], [], null);
  let connections = [];
  let route = 'hierarchy';
  let anchor = null;
  let selection = null;
  let tabStop = null;
  let scale = 1;
  let pending = null;
  let drag = null;
  let nodeButtons = new Map();

  function paint() {
    pending = null;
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
    size.value = percentage(scale);
    zoomIn.disabled = scale >= maxZoom;
    zoomOut.disabled = scale <= zoomFloor();
    queuePaint();
  }

  function setZoom(next, x = viewport.clientWidth / 2, y = viewport.clientHeight / 2) {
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
    for (const [candidate, item] of nodeButtons) item.tabIndex = candidate === tabStop ? 0 : -1;
    button.focus({ preventScroll: true });
    reveal(url);
  }

  function select(url, { focus = false } = {}) {
    selection = url;
    if (nodeButtons.has(url)) tabStop = url;
    for (const [candidate, button] of nodeButtons) {
      button.setAttribute('aria-pressed', String(candidate === selection));
      button.tabIndex = candidate === tabStop ? 0 : -1;
    }
    if (focus) focusNode(url);
    queuePaint();
  }

  function update({ mode, nodes, edges, focusUrl, selectedUrl }) {
    const oldFocus = layer.contains(document.activeElement) ? document.activeElement.dataset.architectureUrl : null;
    const recenter = mode !== route || (mode === 'network' && focusUrl !== anchor);
    nodeButtons = new Map();
    route = mode;
    anchor = focusUrl;
    graph = architectureLayout(mode, nodes, edges, focusUrl);
    element.hidden = nodes.length === 0;
    const tree = mode === 'crawl' || mode === 'directory';
    for (const key of element.querySelectorAll('.architecture-link-marker')) key.hidden = tree;
    relation.hidden = !tree;
    relation.textContent = mode === 'crawl' ? t('Parent to child') : t('Folder hierarchy');
    element.querySelector('#architecture-map-help').textContent = tree
      ? t('Arrows point to children. Use arrow keys to select a URL and Enter to inspect it.')
      : t('Arrows point to link destinations. Use arrow keys from a URL to move focus and Enter to inspect it.');
    scoreKey.hidden = !nodes.some(node => Number.isFinite(node.linkScore));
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

    const lanes = graph.lanes.map(({ x, y, width: laneWidth, label }) => {
      const heading = el('span', { class: 'architecture-map-lane', 'aria-hidden': 'true' }, label);
      heading.style.left = `${x}px`;
      heading.style.top = `${y}px`;
      heading.style.width = `${laneWidth}px`;
      return heading;
    });
    const buttons = nodes.map((node) => {
      const { x, y } = graph.points.get(node.url);
      const evidence = nodeEvidence(node, true);
      const displayed = node.displayUrl || node.url;
      const label = pathLabel(displayed);
      const score = Number.isFinite(node.linkScore) ? `${scoreNumber.format(node.linkScore)}/100` : null;
      const description = t('Inspect {url}, {evidence}, {depth}', {
        url: isolateLtr(displayed), evidence: evidence.text,
        depth: depthLabel(architectureDepth(node), Object.hasOwn(node, 'linkDistance')),
      });
      const button = el('button', { type: 'button', class: 'architecture-map-node', 'aria-description': description,
        title: displayed, dataset: { architectureUrl: node.url, tone: evidence.tone } },
      el('span', { class: 'architecture-node-path' }, label),
      el('span', { class: 'architecture-node-evidence' }, el('span', { title: evidence.text },
        evidence.text.includes(' · ') ? evidence.text.replace(/^HTTP /, '') : evidence.text),
        score && el('small', { class: 'architecture-node-strength', title: `Internal link score ${score}` },
          el('span', { class: 'sr-only' }, t('Internal link score ')), score)));
      button.style.left = `${x}px`;
      button.style.top = `${y}px`;
      button.addEventListener('click', () => {
        select(node.url);
        onSelect(node.url);
      });
      nodeButtons.set(node.url, button);
      return button;
    });
    layer.replaceChildren(...lanes, ...buttons);
    if (!nodeButtons.has(tabStop) || recenter) tabStop = nodeButtons.has(focusUrl) ? focusUrl : nodes[0]?.url;
    select(selectedUrl);
    setWorldSize();
    if (recenter && mode === 'network') reveal(focusUrl, true);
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

  zoomIn.addEventListener('click', () => setZoom(scale * 1.25));
  zoomOut.addEventListener('click', () => setZoom(scale / 1.25));
  fit.addEventListener('click', () => {
    setZoom(fitScale(), 0, 0);
    viewport.scrollTo(0, 0);
  });
  viewport.addEventListener('scroll', queuePaint, { passive: true });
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
  function destroy() {
    resize.disconnect();
    theme.disconnect();
    systemTheme.removeEventListener('change', queuePaint);
    if (pending !== null) window.cancelAnimationFrame(pending);
  }

  return { element, update, select, destroy };
}

// Use the same positions and curves as the canvas. Only generated SVG nodes
// and text go into downloads, never the surrounding report or its credentials.
function vectorMap({ mode, nodes, edges, focusUrl, selectedUrl, radial, caption }, names) {
  const layout = architectureLayout(mode, nodes, edges, focusUrl);
  const circle = radial?.querySelector('svg');
  const w = Math.max(840, circle ? 840 : layout.width + 80);
  const h = circle ? Math.max(620, 60 + radial.querySelectorAll('.sunburst-list button').length * 16) : layout.height;
  const svg = svgNode('svg', { viewBox: `0 0 ${w} ${h + 96}`, width: w, height: h + 96,
    'font-family': 'Vazirmatn, system-ui, sans-serif', 'font-size': 14, fill: '#172c36' });
  svg.append(svgNode('title', {}, caption), svgNode('rect', { width: '100%', height: '100%', fill: '#fff' }));
  const label = (x, y, text, size = 14) => svgNode('text', { x, y, 'font-size': size }, text);
  svg.append(label(20, 30, 'Site architecture · ' + mode, 20),
    label(20, 55, caption.slice(0, Math.floor(w / 9))),
    label(20, 77, ('Selected URL · ' + (names.get(selectedUrl) ?? '—')).slice(0, Math.floor(w / 9))));
  if (circle) {
    const copy = circle.cloneNode(true);
    copy.removeAttribute('aria-hidden');
    for (const [key, value] of Object.entries({ x: 10, y: 100, width: 580, height: 580 })) copy.setAttribute(key, value);
    svg.append(copy);
    for (const [index, control] of [...radial.querySelectorAll('.sunburst-list button')].entries()) {
      const folder = control.dataset.folder;
      const name = [...folder];
      const short = name.length > 16 ? name.slice(0, 11).join('') + '…' + name.slice(-4).join('') : folder;
      const line = label(600, 125 + index * 16, short + control.textContent.slice(folder.length), 12);
      line.append(svgNode('title', {}, control.textContent));
      svg.append(line);
    }
    return svg;
  }
  const group = svgNode('g', { transform: 'translate(0 96)' });
  const marker = svgNode('marker', { id: 'arrow', viewBox: '0 0 10 10', refX: 10, refY: 5, markerWidth: 6, markerHeight: 6, orient: 'auto' });
  marker.append(svgNode('path', { d: 'M0 0L10 5L0 10Z', fill: '#475569' }));
  svg.append(marker, group);
  const links = layout.edges ?? edges;
  for (const id of layout.points.keys()) if (id.startsWith('folder:')) names.set(id, id.slice(7));
  const keys = new Set(links.map(edge => JSON.stringify([edge.sourceUrl, edge.targetUrl])));
  for (const edge of links) {
    const source = layout.points.get(edge.sourceUrl);
    const target = layout.points.get(edge.targetUrl);
    if (!source || !target) continue;
    const reciprocal = source !== target && keys.has(JSON.stringify([edge.targetUrl, edge.sourceUrl]));
    const { start, from, to, end } = curve(source, target, reciprocal);
    const path = svgNode('path', { d: `M${start.x} ${start.y} C${from.x} ${from.y} ${to.x} ${to.y} ${end.x} ${end.y}`,
      stroke: edge.broken ? '#b53037' : '#557585', 'stroke-width': 2, 'stroke-dasharray': edge.followed === 0 ? '4 4' : 'none',
      fill: 'none', 'marker-end': 'url(#arrow)' });
    path.append(svgNode('title', {}, names.get(edge.sourceUrl) + ' → ' + names.get(edge.targetUrl) + (edge.broken ? ' · Broken' : '')));
    group.append(path);
  }
  for (const lane of layout.lanes) group.append(label(lane.x, lane.y + 16, lane.label.slice(0, 27)));
  for (const node of nodes) {
    const { x, y } = layout.points.get(node.url);
    const active = selectedUrl === node.url;
    const item = svgNode('g', { transform: `translate(${x} ${y})` });
    item.append(svgNode('title', {}, names.get(node.url) + ' · ' + nodeEvidence(node).text),
      svgNode('rect', { width, height, rx: 8, fill: active ? '#d9f3f0' : '#f5f8fa', stroke: active ? '#136e75' : '#94a3b8' }),
      label(9, 25, pathLabel(names.get(node.url)).slice(0, 22)), label(9, 49, nodeEvidence(node).text.slice(0, 26), 12));
    group.append(item);
  }
  return svg;
}

export async function exportMap(options, format) {
  const names = new Map(options.nodes.map(n => [n.url, n.displayUrl || n.url]));
  const svg = vectorMap(options, names);
  // Keep the map usable with system fonts if the dashboard has been stopped.
  const font = await fetch('/workbench/export-font.css').then(r => r.ok ? r.text() : '').catch(() => '');
  if (font) svg.append(svgNode('style', {}, font));
  const xml = new XMLSerializer().serializeToString(svg);
  // Include only the bounded, filtered branch. Build text nodes before
  // serialization so addresses and titles cannot become active HTML.
  const scope = new Set(options.nodes.map(node => node.url));
  const links = options.edges.filter(edge => scope.has(edge.sourceUrl) && scope.has(edge.targetUrl));
  const inventory = el('details', {},
    el('summary', {}, `${scope.size} URLs and ${links.length} links in this view`),
    el('h2', {}, t('URLs')),
    el('ul', {}, options.nodes.map(node => el('li', {}, names.get(node.url) + ' · ' + nodeEvidence(node).text))),
    el('h2', {}, 'Links within this view'),
    links.length ? el('ul', {}, links.map(edge => el('li', {},
      names.get(edge.sourceUrl) + ' → ' + names.get(edge.targetUrl) + (edge.broken ? ' · Broken' : '') + (edge.followed === 0 ? ' · Nofollow' : ''))))
      : el('p', {}, 'No links were recorded between these URLs.'));
  const html = `<!doctype html><html lang="en"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1"><title>Site architecture</title>
    <style>
      body{font:16px/1.5 Vazirmatn,system-ui,sans-serif;margin:1rem;background:#fff;color:#172c36;overflow-wrap:anywhere}
      h1{font-size:1.4rem;margin:0 0 .5rem}header{display:flex;flex-wrap:wrap;gap:.5rem}
      button,summary{font:inherit;cursor:pointer;padding:.5rem;min-height:44px;box-sizing:border-box}
      button{border:1px solid #557585;background:#f5f8fa;color:inherit;border-radius:5px}
      button:hover{background:#d9f3f0}summary{color:#136e75;font-weight:600}
      output{display:block;min-height:1.5em;max-height:4.5em;overflow:auto;margin-block:.6rem}
      .viewport{overflow:auto;max-height:70vh;border:1px solid #b7c8ce}
      .viewport>svg{display:block;width:100%;height:auto}
      :focus-visible{outline:3px solid #136e75;outline-offset:2px}
    </style>
    <main><h1>Site architecture</h1>
    <header><button id="minus">Zoom out</button><button id="plus">Zoom in</button><button id="fit">Fit map</button></header>
    <output aria-live="polite" tabindex="0">Focus or select a map item for details.</output>
    <div class="viewport" role="region" aria-label="Architecture map" tabindex="0">${xml}</div>
    ${inventory.outerHTML}</main><script>
    const map=document.querySelector('svg'), output=document.querySelector('output');
    const caption=document.createElement('p');
    caption.textContent=map.querySelector('title').textContent;
    document.querySelector('summary').after(caption);
    let scale=1;
    function zoom(factor){
      const maximum=Math.max(5,2*map.viewBox.baseVal.width/map.parentElement.clientWidth);
      scale=Math.max(.25,Math.min(maximum,scale*factor));
      map.style.width=100*scale+'%';
    }
    document.querySelector('#minus').onclick=()=>zoom(.8);
    document.querySelector('#plus').onclick=()=>zoom(1.25);
    document.querySelector('#fit').onclick=()=>{scale=1;zoom(1);map.parentElement.scrollTo(0,0)};
    for(const title of map.querySelectorAll('g > title,path > title,circle > title')){
      const item=title.parentNode;
      item.setAttribute('tabindex','0');
      item.setAttribute('aria-label',title.textContent);
      item.onfocus=item.onclick=item.onmouseenter=()=>{
        output.textContent=title.textContent;
        output.scrollTop=0;
      };
    }
    </script></html>`;
  const link = el('a', { download: 'site-architecture.' + format });
  link.href = URL.createObjectURL(new Blob([format === 'svg' ? xml : html],
    { type: format === 'svg' ? 'image/svg+xml' : 'text/html' }));
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}
