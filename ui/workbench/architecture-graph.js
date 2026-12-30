import { isolateLtr, language, t } from './locale.js';
import { band, colorModes, legend } from '../studio/src/architecture/colors.js';
import { el } from './core.js';

const width = 186;
const height = 68;
const spacing = 86;
const column = 226;
const rowsPerColumn = 8;
const margin = 22;
const header = 52;
const indexabilityIssues = {
  noindex: 'Noindex', 'canonical-elsewhere': 'Canonical elsewhere', 'robots-blocked': 'Robots blocked',
  redirect: 'Redirect', 'redirect-loop': 'Redirect loop', 'non-html': 'Non-HTML',
};
const scoreNumber = new Intl.NumberFormat(language, { maximumFractionDigits: 1 });

const clamp = (number, low, high) => Math.min(high, Math.max(low, number));

function depthLabel(depth, observed) {
  if (!observed) return Number.isInteger(depth) ? t('Recorded crawl depth {depth}', { depth: scoreNumber.format(depth) }) : t('Unknown recorded crawl depth');
  if (depth === 0) return t('Starting URL');
  return Number.isInteger(depth) ? t(depth === 1 ? '{count} click' : '{count} clicks', { count: scoreNumber.format(depth) }) : t('Unknown link distance');
}

const architectureDepth = (node) => Object.hasOwn(node, 'linkDistance') ? node.linkDistance : node.depth;

export function mapLabel(node, short = false) {
  const url = node.displayUrl || node.url;
  return (node.variant ? '#' + node.variant + ' · ' : '') + (short ? pathLabel(url) : url);
}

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
    const links = localized ? t('{count} inlinks', { count: scoreNumber.format(inlinkCount) }) : `${inlinkCount} inlinks`;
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
  const root = branch(t('All folders'));
  const hosts = new Set(nodes.map(node => new URL(node.url).origin));
  for (const { url } of nodes) {
    const address = new URL(url);
    const path = folders(address).map(name => name + '/');
    if (hosts.size > 1) path.unshift(address.origin);
    let current = root;
    current.urls.push(url);
    for (const name of [...path, t('Pages here')]) {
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
    label: mapLabel(node) + ' · ' + node.pathSource, children: new Map(), urls: [],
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

export function directoryHierarchy(nodes) {
  const parent = new Map();
  const branches = new Map();
  for (const { url } of nodes) {
    const address = new URL(url);
    let id = 'folder:' + address.origin + '/';
    if (!branches.has(id)) branches.set(id, { label: address.host, urls: [] });
    branches.get(id).urls.push(url);
    for (const part of folders(address)) {
      const child = id + part + '/';
      if (!branches.has(child)) {
        branches.set(child, { label: part + '/', urls: [] });
        parent.set(child, { sourceUrl: id, targetUrl: child });
      }
      branches.get(child).urls.push(url);
      id = child;
    }
    parent.set(url, { sourceUrl: id, targetUrl: url });
  }
  return { parent, branches };
}

function treeLayout(layout, nodes, directory) {
  const { parent, branches } = directoryHierarchy(directory ? nodes : []);
  const byUrl = new Map(nodes.map((n) => [n.url, n]));
  if (!directory) {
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
    if (!byUrl.has(id)) layout.lanes.push({ x, y: y + 18, width, label: branches.get(id).label });
  }
  for (const key of branches.keys()) if (!parent.has(key)) place(key, 0);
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
  else if (mode === 'directory-map') {
    const { parent, branches } = directoryHierarchy(nodes);
    layout.branches = branches;
    layout.edges = [...parent.values()];
    forceLayout(layout, [...branches.keys()].map(url => ({ url })).concat(nodes), layout.edges);
  } else if (mode === 'crawl' || mode === 'directory') treeLayout(layout, nodes, mode === 'directory');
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

// Use the same positions and curves as the canvas. Only generated SVG nodes
// and text go into downloads, never the surrounding report or its credentials.
function containment(edge, names) {
  return 'Virtual folder ' + names.get(edge.sourceUrl) + ' contains '
    + (edge.targetUrl.startsWith('folder:') ? 'virtual folder ' : 'URL ') + names.get(edge.targetUrl);
}

function vectorMap({ mode, color, nodes, edges, selectedUrl, radial, caption }, names, layout) {
  const circle = radial?.querySelector('svg');
  const keysForMap = legend(color, !!circle);
  const w = Math.max(840, circle ? (keysForMap.length ? 1100 : 840) : layout.width + 80, keysForMap.length * 226);
  const top = keysForMap.length ? 156 : 96;
  const h = circle ? Math.max(620, 60 + radial.querySelectorAll('.sunburst-list button').length * 16) : layout.height;
  const svg = svgNode('svg', { viewBox: `0 0 ${w} ${h + top}`, width: w, height: h + top,
    'font-family': 'Vazirmatn, system-ui, sans-serif', 'font-size': 14, fill: '#172c36' });
  svg.append(svgNode('title', {}, caption), svgNode('rect', { width: '100%', height: '100%', fill: '#fff' }));
  const label = (x, y, text, size = 14) => svgNode('text', { x, y, 'font-size': size }, text);
  svg.append(label(20, 30, layout.branches ? 'Directory map · Virtual folders · Containment only' : 'Site architecture · ' + mode, 20),
    label(20, 55, caption.slice(0, Math.floor(w / 9))),
    label(20, 77, ('Selected URL · ' + (names.get(selectedUrl) ?? '—')).slice(0, Math.floor(w / 9))));
  if (keysForMap.length) {
    svg.append(label(20, 101, colorModes[color] + (circle ? ' · ' + t('Mixed branches contain several color bands.') : '')));
    keysForMap.forEach(([text, fill], i) => {
      const x = 20 + i * w / keysForMap.length;
      svg.append(svgNode('rect', { x, y: 118, width: 10, height: 10, fill }), label(x + 15, 128, text, 12));
    });
  }
  if (circle) {
    const copy = circle.cloneNode(true);
    copy.removeAttribute('aria-hidden');
    for (const [key, value] of Object.entries({ x: 10, y: top + 4, width: 580, height: 580 })) copy.setAttribute(key, value);
    svg.append(copy);
    for (const [index, control] of [...radial.querySelectorAll('.sunburst-list button')].entries()) {
      const folder = control.dataset.folder;
      const name = [...folder];
      const short = name.length > 16 ? name.slice(0, 11).join('') + '…' + name.slice(-4).join('') : folder;
      const line = label(600, top + 29 + index * 16, short + control.textContent.slice(folder.length), 12);
      line.append(svgNode('title', {}, control.textContent));
      svg.append(line);
    }
    return svg;
  }
  const group = svgNode('g', { transform: 'translate(0 ' + top + ')' });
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
    path.append(svgNode('title', {}, layout.branches ? containment(edge, names) : names.get(edge.sourceUrl) + ' → ' + names.get(edge.targetUrl) + (edge.broken ? ' · Broken' : '')));
    group.append(path);
  }
  for (const [id, branch] of layout.branches ?? []) {
    const { x, y } = layout.points.get(id);
    const item = svgNode('g', { transform: `translate(${x} ${y})` });
    const text = 'Virtual folder · ' + branch.urls.length + (branch.urls.length === 1 ? ' URL' : ' URLs');
    item.append(svgNode('title', {}, names.get(id) + ' · ' + text),
      svgNode('rect', { width, height, rx: 8, fill: '#fff', stroke: '#557585', 'stroke-dasharray': '5 3' }),
      label(9, 25, branch.label.slice(0, 20)), label(9, 49, text, 12));
    group.append(item);
  }
  for (const lane of layout.lanes) group.append(label(lane.x, lane.y + 16, lane.label.slice(0, 27)));
  for (const node of nodes) {
    const { x, y } = layout.points.get(node.url);
    const active = selectedUrl === node.url;
    const item = svgNode('g', { transform: `translate(${x} ${y})` });
    const mark = band(color, node);
    const text = mark?.[0] ?? nodeEvidence(node).text;
    item.append(svgNode('title', {}, names.get(node.url) + ' · ' + text),
      svgNode('rect', { width, height, rx: 8, fill: active ? '#d9f3f0' : '#f5f8fa', stroke: active ? '#136e75' : '#94a3b8' }),
      label(9, 25, mapLabel(node, true).slice(0, 22)), label(9, 49, text.slice(0, 26), 12));
    if (mark) item.append(svgNode('rect', {x: 0, y: 7, width: 5, height: height - 14, fill: mark[1]}));
    group.append(item);
  }
  return svg;
}

export async function exportMap(options, format) {
  const names = new Map(options.nodes.map(n => [n.url, mapLabel(n)]));
  const layout = architectureLayout(options.mode, options.nodes, options.edges, options.focusUrl);
  const svg = vectorMap(options, names, layout);
  // Keep the map usable with system fonts if the dashboard has been stopped.
  const font = await fetch('/workbench/export-font.css').then(r => r.ok ? r.text() : '').catch(() => '');
  if (font) svg.append(svgNode('style', {}, font));
  const xml = new XMLSerializer().serializeToString(svg);
  // Include only the bounded, filtered branch. Build text nodes before
  // serialization so addresses and titles cannot become active HTML.
  const scope = new Set(options.nodes.map(node => node.url));
  const links = layout.branches ? layout.edges : options.edges.filter(edge => scope.has(edge.sourceUrl) && scope.has(edge.targetUrl));
  const inventory = el('details', {},
    el('summary', {}, layout.branches ? `${scope.size} URLs in ${layout.branches.size} virtual folders` : `${scope.size} URLs and ${links.length} links in this view`),
    el('h2', {}, t('URLs')),
    el('ul', {}, options.nodes.map(node => el('li', {}, names.get(node.url) + ' · ' + (band(options.color, node)?.[0] ?? nodeEvidence(node).text)))),
    el('h2', {}, layout.branches ? 'Folder containment' : 'Links within this view'),
    links.length ? el('ul', {}, links.map(edge => el('li', {},
      layout.branches ? containment(edge, names) : names.get(edge.sourceUrl) + ' → ' + names.get(edge.targetUrl) + (edge.broken ? ' · Broken' : '') + (edge.followed === 0 ? ' · Nofollow' : ''))))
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

export { architectureDepth, clamp, depthLabel, drawEdge, height, nodeEvidence, scoreNumber, width };
