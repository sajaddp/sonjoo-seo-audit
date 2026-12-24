import { api, el, table } from './core.js';

const unknown = 'Unmeasured';
function languages(tags, region = false) {
  if (!tags) return [unknown];
  if (!tags.length) return ['Absent'];
  return [...new Set(tags.map(tag => {
    if (tag === 'x-default') return tag;
    try {
      const locale = new Intl.Locale(tag);
      return region ? locale.region || 'No region' : locale.baseName;
    } catch { return 'Invalid'; }
  }))];
}
export const metrics = {
  'Language coverage': r => !r.languages ? unknown : r.languages.html.length
    ? r.languages.alternates.length ? 'Both' : 'HTML only'
    : r.languages.alternates.length ? 'Alternates only' : 'Neither',
  'HTML lang': r => languages(r.languages?.html),
  'Alternate tags': r => languages(r.languages?.alternates),
  'HTML region': r => languages(r.languages?.html,true),
  'Alternate regions': r => languages(r.languages?.alternates,true),
};

function show(rows, host, urlLink) {
  const view = el('select', {'aria-label':'Distribution'}, Object.keys(metrics).map(name=>el('option',{},name)));
  const filter = el('input', {placeholder:'Filter groups', 'aria-label':'Filter groups'});
  const graph = el('div', {class:'stack'});
  const list = el('div', {class:'stack'});
  function select(label, group) {
    const more = el('button', { type:'button', onclick:()=>display(offset+50) },'Next');
    const previous = el('button', { type:'button', onclick:()=>display(offset-50) },'Previous');
    const results = el('div');
    let offset = 0;
    function display(start) {
      offset = start;
      results.replaceChildren(table(['URL','Group'],group.slice(start,start+50).map(r=>[urlLink(r.url), label]),{label}));
      previous.disabled = !start;
      more.disabled = start+50>=group.length;
    }
    const save = el('button', { onclick:()=>{
      const output=group.map(r=>({url:r.url,metric:view.value,group:label}));
      const link=el('a',{download:'selection.json',href:URL.createObjectURL(new Blob([JSON.stringify(output)],{type:'application/json'}))});
      link.click(); setTimeout(()=>URL.revokeObjectURL(link.href),1000);
    } }, 'Export selection');
    list.replaceChildren(el('h3',{tabindex:'-1'},label+' · '+group.length), results, el('div',{class:'row'},previous,more,save));
    display(0);
    list.firstChild.focus();
  }
  function draw() {
    list.replaceChildren();
    const groups = new Map();
    for (const row of rows) {
      for (const label of [metrics[view.value](row)].flat()) {
        if (!groups.has(label)) groups.set(label,[]);
        groups.get(label).push(row);
      }
    }
    const visible = [...groups].filter(([key])=>key.toLowerCase().includes(filter.value.toLowerCase())).sort((a,b)=>b[1].length-a[1].length);
    graph.replaceChildren(el('p',{},'Showing '+Math.min(100,visible.length)+' of '+visible.length+' groups. Alternate groups can overlap.'),
      table(['Group','URLs','Share of displayed URLs'],visible.slice(0,100).map(([label,group])=>[
        el('button',{onclick:()=>select(label,group)},label),String(group.length),
        el('div', {class:'row'},el('meter',{min:0,max:rows.length,value:group.length,'aria-label':label}), (100*group.length/rows.length).toFixed(1)+'%')
      ]),{label:view.value}));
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
    try {
      const rows = [];
      let total;
      do {
        params.set('offset',rows.length);
        const data = await api(endpoint+'?'+params,{signal});
        if (signal.aborted || !data.rows.length) break;
        total = data.total;
        rows.push(...data.rows);
      } while (rows.length<total && rows.length<2000);
      if (signal.aborted) return;
      content.textContent = rows.length ? 'First '+rows.length+' of '+total+' matching URLs in inventory order. Narrow the filters to inspect smaller segments.' : 'No matching pages';
      if (rows.length) show(rows,content,urlLink);
    } catch(error) { if (!signal.aborted) content.textContent=error.message; }
  };
  return root;
}
