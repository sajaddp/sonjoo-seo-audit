import { api, el, table } from './core.js';

const unknown = 'Unmeasured';
function languages(tags, region = false, html = false) {
  if (!tags) return [unknown];
  if (!tags.length) return ['Absent'];
  return [...new Set(tags.map(tag => {
    if (tag.toLowerCase() === 'x-default') return html ? 'Invalid' : 'x-default';
    try {
      const locale = new Intl.Locale(tag);
      return region ? locale.region || 'No region' : locale.baseName;
    } catch { return 'Invalid'; }
  }))];
}
function band(n, thresholds) {
  if (!Number.isFinite(n)) return unknown;
  const i = thresholds.findIndex(cut => n < cut);
  return i < 0 ? thresholds.at(-1)+'+' : i ? thresholds[i-1]+'–<'+thresholds[i] : '<'+thresholds[0];
}
function lengthGroup(n, count, thresholds) {
  if (count === 0) return 'Absent';
  if (count > 1) return 'Multiple';
  if (n === 0) return 'Empty';
  return band(n,thresholds);
}
export const metrics = {
  'Canonical declarations': r => r.canonicalEvidence?.state ?? unknown,
  'Canonical × indexability': r => (r.canonicalEvidence?.state ?? unknown)+' · '+(r.indexability || unknown),
  'Followed incoming occurrences': r => band(r.followedOccurrences,[1,5,10,25,100]),
  'Distinct referring pages · all link types': r => r.inlinkCount === 0 && r.followedOccurrences == null
    ? unknown : band(r.inlinkCount,[1,5,10,25,100]),
  'Link score by shortest link distance': r => r.linkScore == null || r.linkDistance == null ? unknown :
    'Distance '+r.linkDistance+' · Score '+band(r.linkScore,[10,25,50,75,90]),
  'Main text · words': r => band(r.wordCount,[100,300,500,1000,2500]),
  'Flesch reading ease · eligible English only': r => band(r.contentStats?.readingEase,[30,50,60,70,80,90]),
  'Title · characters': r => lengthGroup(r.contentStats?.title,r.contentStats?.titles,[30,60,80]),
  'Description · characters': r => lengthGroup(r.contentStats?.description,r.contentStats?.descriptions,[70,120,160]),
  'H1 · characters': r => lengthGroup(r.contentStats?.heading,r.h1Count,[20,60,100]),
  'Image alt · pages with occurrences': r => {
    const images = r.contentStats?.images;
    if (!images) return unknown;
    if (!images.some(Boolean)) return 'No images';
    return imageCategories.filter((_,i)=>images[i]);
  },
  'Language coverage': r => {
    if (!r.languages) return unknown;
    const {html,alternates,truncated} = r.languages;
    if (truncated) return 'Incomplete';
    if (languages(html,false,true).includes('Invalid') || languages(alternates).includes('Invalid')) return 'Invalid';
    return html.length ? alternates.length ? 'Both' : 'HTML only' : alternates.length ? 'Alternates only' : 'Neither';
  },
  'HTML lang': r => languages(r.languages?.html,false,true),
  'Alternate tags': r => languages(r.languages?.alternates),
  'HTML region': r => languages(r.languages?.html,true,true),
  'Alternate regions': r => languages(r.languages?.alternates,true),
};

const imageCategories = ['Missing alt', 'Empty alt (may be decorative)', 'Nonempty alt', 'Empty alt with presentation or hidden markup'];

export function imageOccurrences(row, label) {
  const values = row.contentStats?.images;
  if (!values) return null;
  const index = imageCategories.indexOf(label);
  return index < 0 ? 0 : values[index] ?? 0;
}

export function summarize() {
  const groups = new Map(Object.keys(metrics).map(name => [name, new Map()]));
  const images = imageCategories.map(() => 0);
  const points = [];
  let total = 0;
  function add(row) {
    total++;
    for (const [name, counts] of groups) {
      for (const label of new Set([metrics[name](row)].flat())) {
        counts.set(label, (counts.get(label) ?? 0) + 1);
      }
    }
    images.forEach((_, index) => { images[index] += row.contentStats?.images?.[index] ?? 0; });
    if (points.length < 2000 && Number.isFinite(row.linkScore) && Number.isFinite(row.linkDistance)) {
      points.push({linkDistance: row.linkDistance, linkScore: row.linkScore});
    }
  }
  return {add, groups, images, points, get total() { return total; }};
}

function show(summary, scan, host, urlLink) {
  let selection;
  function reset() {
    selection?.abort();
    list.replaceChildren();
  }
  const view = el('select', {'aria-label':'Distribution'}, Object.keys(metrics).map(name=>el('option',{},name)));
  const filter = el('input', {placeholder:'Filter groups', 'aria-label':'Filter groups'});
  const graph = el('div', {class:'stack'});
  const list = el('div', {class:'stack'});
  async function select(label, count, metric = view.value) {
    reset();
    selection = new AbortController();
    const {signal} = selection;

    const group = [];
    const status = el('p', {role:'status'}, 'Loading matching URLs…');
    list.append(status);
    let cursor = 0;
    let displayed = 0;
    async function load() {
      displayed += group.length;
      group.length = 0;
      status.textContent = 'Loading matching URLs…';
      list.replaceChildren(status);
      try {
        for await (const row of scan(cursor, signal)) {
          cursor++;
          if ([metrics[metric](row)].flat().includes(label)) group.push(row);
          if (group.length === Math.min(2000, count - displayed)) break;
        }
        if (signal.aborted) return;
        if (group.length !== Math.min(2000, count - displayed)) throw new Error('Inventory changed. Reopen distributions.');
      } catch (error) { if (!signal.aborted) status.textContent = error.message; return; }
      const next = displayed + group.length < count;
      const title = el('h3',{tabindex:'-1'},label+' · '+(displayed+1)+'–'+(displayed+group.length)+' of '+count);
      list.replaceChildren(title, results, el('div',{class:'row'},previous,more,save,
        next && el('button',{onclick:load},'Load next URLs'),
        displayed > 0 && el('button',{onclick:()=>select(label,count,metric)},'Back to first URLs')));
      display(0);
      title.focus();
    }
    const more = el('button', { type:'button', onclick:()=>display(offset+50) },'Next');
    const previous = el('button', { type:'button', onclick:()=>display(offset-50) },'Previous');
    const results = el('div');
    let offset = 0;
    function display(start) {
      offset = start;
      const images = metric.startsWith('Image alt');
      const language = /^(Language|HTML|Alternate)/.test(metric);
      const content = /^(Main text|Flesch|Title|Description|H1)/.test(metric);
      const columns = images ? ['URL', 'Group', 'Image occurrences', 'Examples · up to 3 per page'] :
        language ? ['URL','Group','HTML lang','Alternate tags'] :
        content ? ['URL','Group','Words','Title length','Description length','H1 length','Reading ease'] :
        ['URL', 'Group', 'Link score', 'Referring pages', 'Followed occurrences', 'Shortest distance', 'Canonical declarations'];
      const cells = group.slice(start, start + 50).map(r => images
        ? [urlLink(r.url), label, imageOccurrences(r, label) ?? '—',
          r.contentStats?.imageExamples?.filter(i=>i.category===imageCategories.indexOf(label))
            .map(i=>'#'+i.position+' '+(i.url || 'Source unavailable')+(i.queryRedacted?' (query hidden)':'')).join(', ') || '—']
        : language ? [urlLink(r.url),label,r.languages?.html.join(', ') || '—',
          (r.languages?.alternates.join(', ') || '—') + (r.languages?.truncated ? ' (first 128 annotations)' : '')]
        : content ? [urlLink(r.url),label,r.wordCount ?? '—',r.contentStats?.title ?? '—',r.contentStats?.description ?? '—',
          r.contentStats?.heading ?? '—',r.contentStats?.readingEase ?? '—']
        : [urlLink(r.url), label, r.linkScore ?? '—',
          r.inlinkCount === 0 && r.followedOccurrences == null ? '—' : r.inlinkCount ?? '—',
          r.followedOccurrences ?? '—', r.linkDistance ?? '—',
          r.canonicalEvidence?.sources.map(s => s.source + ' · ' + (s.destination || 'Invalid') + (s.queryRedacted ? ' (query hidden)' : '') + ' · ' + [s.status ? 'HTTP '+s.status : 'Status unknown',s.indexability].filter(Boolean).join(' · ')).join(', ') || '—']);
      results.replaceChildren(table(columns, cells, {label}));
      previous.disabled = !start;
      more.disabled = start+50>=group.length;
    }
    const save = el('button', { onclick:()=>{
      const output = group.map(r => ({
        url: r.url, metric, group: label, score: r.linkScore,
        referringPages: r.inlinkCount === 0 && r.followedOccurrences == null ? null : r.inlinkCount,
        followedOccurrences: r.followedOccurrences, linkDistance: r.linkDistance,
        canonical: r.canonicalEvidence, indexability: r.indexability, languages: r.languages,
        content: r.contentStats, words: r.wordCount,
        imageOccurrences: metric.startsWith('Image alt') ? imageOccurrences(r, label) : undefined,
      }));
      const link=el('a',{download:'selection.json',href:URL.createObjectURL(new Blob([JSON.stringify(output)],{type:'application/json'}))});
      link.click(); setTimeout(()=>URL.revokeObjectURL(link.href),1000);
    } }, count > 2000 ? 'Export loaded URLs' : 'Export selection');
    await load();
  }
  function draw() {
    reset();
    const pair = [['HTML lang','Alternate tags'],['HTML region','Alternate regions']].find(names=>names.includes(view.value));
    const note = view.value.startsWith('Canonical') ? 'Another target may be intentional. Status uses recorded responses only.'
      : pair || view.value === 'Language coverage' ? 'Alternate groups may overlap. Up to 128 annotations per page. Incomplete pages have additional annotations.'
      : view.value.startsWith('Image alt') ? 'Pages can appear in more than one group.' : '';
    graph.replaceChildren(el('div', {class:'distribution-tables'}, (pair || [view.value]).map(metric=>{
      const groups = summary.groups.get(metric);
      const visible = [...groups].filter(([key])=>key.toLowerCase().includes(filter.value.toLowerCase())).sort((a,b)=>b[1]-a[1]);
      return el('div', {class:'stack'}, el('h3',{},metric),
        el('p',{},'Showing '+Math.min(100,visible.length)+' of '+visible.length+' groups.'),
        table(['Group','URLs','Share of matching URLs'],visible.slice(0,100).map(([label,group])=>[
          el('button',{onclick:()=>select(label,group,metric)},label),String(group),
          el('div', {class:'row'},el('meter',{min:0,max:summary.total,value:group,'aria-label':label}), (100*group/summary.total).toFixed(1)+'%')
        ]),{label:metric}));
    })));
    if (note) graph.prepend(el('p',{},note));
    if (view.value.startsWith('Image alt')) {
      const counts = imageCategories.map((label, index) => [label,
        summary.images[index]]);
      const total = counts.reduce((sum, [, count]) => sum + count, 0);
      graph.prepend(table(['Image alternatives', 'Occurrences', 'Share of measured images'],
        counts.map(([label, count]) => [label, count, total ? (100 * count / total).toFixed(1) + '%' : '—']),
        {label: 'Image occurrences'}));
    }
    if (view.value === 'Link score by shortest link distance') {
      const points = summary.points;
      if (!points.length) return;
      graph.prepend(el('p',{},'Plot shows the first '+points.length+' measured URLs (up to 2,000). Counts include all matching URLs.'));
      const plot = el('canvas',{width:720,height:250,role:'img','aria-label':'Shortest link distance versus link score. Select a region using the table.'});
      const ctx = plot.getContext('2d');
      const depth = Math.max(1,...points.map(r=>r.linkDistance));
      const high = Math.max(1,...points.map(r=>r.linkScore));
      ctx.fillStyle = getComputedStyle(host.closest('.investigation-disclosure')).backgroundColor;
      ctx.fillRect(0,0,plot.width,plot.height);
      ctx.fillStyle = getComputedStyle(host).color;
      ctx.fillText('Score '+high.toFixed(1),5,12);
      ctx.fillText('0',30,229);
      ctx.fillText('Shortest link distance · 0 to '+depth,235,243);
      ctx.fillRect(40,18,1,206); ctx.fillRect(40,224,670,1);
      ctx.globalAlpha=.6;
      for (const point of points) {
        ctx.beginPath(); ctx.arc(40+point.linkDistance*665/depth,224-200*point.linkScore/high,3,0,Math.PI*2); ctx.fill();
      }
      graph.prepend(plot);
    }
  }
  view.onchange=()=>{filter.value='';draw();};
  filter.oninput=draw;
  host.append(el('div',{class:'row'},view,filter),graph,list);
  draw();
}

export function distributions(endpoint, selection, urlLink) {
  let controller;
  const content = el('div', {class:'stack'});
  const root = el('details', {class:'investigation-disclosure'},el('summary',{},'Page distributions'),content);
  root.ontoggle = async () => {
    controller?.abort();
    if (!root.open) return;
    controller = new AbortController();
    const {signal} = controller;
    const params = new URLSearchParams(selection());
    params.set('limit',200);
    content.textContent = 'Loading selected pages…';
    const summary = summarize();
    // Keep at most one drill-down batch in memory, even on large sites.
    const cache = [];
    let total;
    async function* scan(offset, localSignal) {
      const request = AbortSignal.any([signal, localSignal]);
      if (total !== undefined && cache.length === total) {
        yield* cache.slice(offset);
        return;
      }
      do {
        params.set('offset', offset);
        const data = await api(endpoint+'?'+params,{signal:request});
        request.throwIfAborted();
        total ??= data.total;
        if (total !== data.total || (!data.rows.length && offset < total) || offset + data.rows.length > total) {
          throw new Error('Inventory changed. Reopen distributions.');
        }
        yield* data.rows;
        offset += data.rows.length;
      } while (offset < total);
    }
    try {
      for await (const row of scan(0, signal)) {
        if (total <= 2000) cache.push(row);
        summary.add(row);
        if (summary.total % 200 === 0) content.textContent = 'Processed '+summary.total+' of '+total+' URLs…';
      }
      if (signal.aborted) return;
      content.textContent = total ? total+' matching URLs. Select a group for details and export.' : 'No matching pages';
      if (total) show(summary,scan,content,urlLink);
    } catch(error) { if (!signal.aborted) content.textContent=error.message; }
  };
  return root;
}
