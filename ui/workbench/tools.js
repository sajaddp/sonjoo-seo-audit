import { t } from './locale.js';
import { api, el, icon, pageHeader, safeAddress } from './core.js';

function field(label, input) {
  return el('label', { class: 'field' }, label, input);
}

function copyButton(getText) {
  const status = el('span', { role: 'status' });
  return el('div', { class: 'row' }, el('button', { type: 'button', onclick: async () => {
    try {
      const text = getText();
      if (!text) return;
      await navigator.clipboard.writeText(text);
      status.textContent = t('Copied');
    } catch { status.textContent = t('Clipboard unavailable. Select the text and copy manually.'); }
  } }, t('Copy')), status);
}

const tags = ['source', 'medium', 'campaign', 'term', 'content'];
export function campaign(destination, values, replace) {
  let url;
  try { url = new URL(destination); } catch { return { error: 'Enter an absolute URL, including https:// or http://.' }; }
  if (!/^https?:\/\//i.test(destination) || !safeAddress(destination) || url.username || url.password)
    return { error: 'Use an HTTP or HTTPS address without credentials.' };
  const existing = [];
  for (const [key, value] of [...url.searchParams]) {
    if (!tags.some(tag => key.toLowerCase() === 'utm_' + tag)) continue;
    existing.push(key + '=' + value);
    url.searchParams.delete(key);
  }
  if (existing.length && !replace) return { existing, error: 'Confirm replacement or edit the destination.' };
  for (const tag of tags) {
    const value = values[tag]?.trim();
    if (value) url.searchParams.set('utm_' + tag, value);
    else if (!['term','content'].includes(tag)) return { existing, error: 'Enter the campaign ' + (tag === 'campaign' ? 'name' : tag) + '.' };
  }
  return { existing, url: url.href };
}

function builder() {
  const destination = el('input', { type: 'url', dir: 'ltr', placeholder: 'https://example.com/' });
  const inputs = ['newsletter', 'email', 'spring_sale', 'shoes', 'header_link']
    .map(placeholder => el('input', { dir: 'auto', placeholder }));
  const accept = el('input', { type: 'checkbox' });
  const existing = el('div', { class: 'stack' });
  const preview = el('textarea', { readonly: true, dir: 'ltr', rows: 3 });
  const status = el('p', { role: 'status' });
  const copy = copyButton(() => preview.value);
  function update(event) {
    if (event?.target === destination) accept.checked = false;
    const result = campaign(destination.value.trim(), Object.fromEntries(tags.map((tag,i) => [tag, inputs[i].value])), accept.checked);
    existing.hidden = !result.existing?.length;
    existing.firstChild.textContent = result.existing?.join(' · ') || '';
    preview.value = result.url || '';
    copy.hidden = !result.url;
    status.textContent = destination.value ? t(result.error) || '' : t('Enter a destination, source, medium and campaign name.');
    copy.lastChild.textContent = '';
  }
  existing.append(el('p', { dir: 'ltr' }), el('label', {}, accept, ' ', t('Replace existing campaign fields, including empty optional fields')));
  update();
  return el('div', { class: 'panel tool-panel stack', oninput: update },
    field(t('Destination'), destination), existing,
    el('div', { class: 'campaign-fields' }, [t('Source'), t('Medium'), t('Campaign name'), t('Term (optional)'), t('Content (optional)')].map((label,i) => field(label, inputs[i]))),
    status, field(t('Campaign URL'), preview), copy);
}

export function renderTools(main, path) {
  const tools = [
    { href: '/tools/utm', title: t('UTM link builder'), icon: 'link', render: builder,
      description: t('Add campaign tags to a link so you can see which email, ad or post brought visitors to your site.') },
    { href: '/tools/draft', title: t('Draft content analysis'), icon: 'reports', render: draftEditor,
      description: t('Paste a draft to count words and find repeated phrases before you publish.') },
    { href: '/tools/keyword-gaps', title: t('Competitor keyword gaps'), icon: 'logs', render: gapsEditor,
      description: t('Import rankings to find missed keywords or compare your content with organic search results.') },
  ];
  const tool = tools.find(item => item.href === path);
  const title = t('SEO tools');
  const directory = () => el('ul', { class: 'panel tool-directory' }, tools.map(item =>
    el('li', {}, el('a', { href: item.href },
      icon(item.icon, 22), el('div', {}, el('h2', {}, item.title), el('p', {}, item.description)), icon('arrow', 18)))));
  main.replaceChildren(el('div', { class: 'seo-tools' },
    pageHeader(tool ? { title: tool.title, description: tool.description,
      breadcrumb: el('a', { class: 'tools-back', href: '/tools' }, icon('arrow', 16), title) }
      : { title, description: t('Use these tools without starting an audit or changing a saved report.') }),
    tool ? tool.render() : directory()));
}

export function snippet(row) {
  const title = el('input', { dir: 'auto' });
  const description = el('textarea', { dir: 'auto', rows: 3 });
  const mode = el('select', {}, el('option', {}, 'Desktop'), el('option', {}, 'Mobile'));
  const headline = el('div', { dir: 'auto' });
  const text = el('div', { dir: 'auto' });
  const preview = el('div', { class: 'search-preview' }, el('bdi', {}, row.url), headline, text);
  function update() {
    preview.classList.toggle('mobile', mode.value === 'Mobile');
    headline.textContent = title.value || 'Missing title';
    text.textContent = description.value || 'Missing description';
  }
  function reset() {
    title.value = row.title || '';
    description.value = row.metaDescription || '';
    update();
  }
  reset();
  return el('section', { class: 'stack', oninput: update }, el('p', {}, 'Approximation only. Search engines may rewrite both fields for each query.'),
      field('Layout', mode), preview, field('Proposed title', title), field('Proposed description', description),
      el('div', { class: 'row' }, copyButton(() => [title.value, description.value].join('\n')),
        el('button', { type: 'button', onclick: reset }, 'Reset draft')),
      el('p', {}, 'Recorded title · ', el('bdi', {}, row.title || 'Missing')),
      el('p', {}, 'Recorded description · ', el('bdi', {}, row.metaDescription || 'Missing')));
}

function draftEditor() {
  const language = el('select', {}, ...[['en','English'],['fa','Persian'],['und','Other']].map(([value,label]) => el('option',{value},t(label))));
  const text = el('textarea', { dir: 'auto', rows: 8, maxlength: 32000, autocomplete: 'off' });
  const result = el('div', { class: 'stack', 'aria-live': 'polite' });
  let revision = 0;
  async function analyze() {
    const current = ++revision;
    result.textContent = t('Analyzing…');
    try {
      const report = await api('/api/draft', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ text: text.value, language: language.value }) });
      if (current !== revision) return;
      result.replaceChildren(el('h2', {}, t('Words') + ' · ' + report.words + ' · ' + language.selectedOptions[0].textContent),
        ...report.checks.map(check => el('p', {}, check.message)),
        el('p', {}, t('Select a phrase to highlight its first use. Percentages compare phrases of the same length.')),
        ...report.groups.map(({total,items},i) => el('details', {}, el('summary', {}, t(['Words','Bigrams','Trigrams'][i]) + ' · ' + total),
          items.map(item => el('button', { type:'button', dir:'auto', onclick: () => {
            text.focus(); text.setSelectionRange(item.start, item.end);
          } }, item.example + ' · ' + item.count + ' · ' + (100 * item.count / total).toFixed(2) + '%')))));
    } catch (error) { if (current === revision) result.textContent = error.message; }
  }
  return el('div', { class: 'panel tool-panel stack', oninput: () => { revision++; result.replaceChildren(); } },
    field(t('Language'), language), field(t('Draft text'), text),
    el('div', { class: 'row' }, el('button', { class: 'primary', onclick: analyze }, t('Analyze draft')),
      el('span', { class: 'muted' }, t('Sonjoo analyzes this text locally without saving it.'))), result);
}

export function matchTarget(value, target) {
  const tokens = input => Array.from(new Intl.Segmenter(undefined, { granularity: 'word' })
    .segment(input.normalize('NFC').toLowerCase()), entry => entry.isWordLike ? entry.segment : null).filter(Boolean);
  const words = tokens(value || '');
  const wanted = tokens(target);
  if (!wanted.length || !words.length) return 'Missing input';
  if (words.some((_, index) => wanted.every((part,i) => words[index+i] === part))) return 'Full phrase';
  return wanted.some(word => words.includes(word)) ? 'Partial' : 'Absent';
}

function projectNotes(domain, url, status) {
  let revision;
  let pending = Promise.resolve();
  let edit = 0;
  const request = data => api('/api/project-notes', {
    method:'POST', headers:{'Content-Type':'application/json'},
    body:JSON.stringify({domain,url,revision,data}),
  });
  return {
    async read() {
      const current = await request();
      revision = current.revision;
      return current.data;
    },
    changed() {
      edit++;
      status.textContent = 'Unsaved changes';
    },
    save(data) {
      const current = ++edit;
      status.textContent = 'Saving…';
      const snapshot = structuredClone(data);
      pending = pending.then(async () => {
        try {
          revision = (await request(snapshot)).revision;
          if (current === edit) status.textContent = 'Saved locally.';
        } catch (error) {
          if (current === edit) status.textContent = 'Not saved. ' + error.message;
        }
      });
    },
  };
}

export function targetEditor(row, context) {
  if (!safeAddress(row.url)) return null;
  const url = new URL(row.url);
  const domain = context?.audit?.domain || new URL(context?.result?.url || row.url).hostname;
  const input = el('input', { maxlength: 180, dir: 'auto', autocomplete: 'off' });
  const result = el('div', { class: 'stack', 'aria-live':'polite' });
  const status = el('span', { role:'status' });
  let path = url.pathname;
  try { path = decodeURIComponent(path); } catch { /* Retain malformed paths as recorded. */ }
  function show() {
    result.replaceChildren();
    if (!input.value.trim()) return;
    for (const [label,value] of [[t('Title'),row.title],[t('Meta description'),row.metaDescription],['H1',row.h1],['Path',path]]) {
      const match = label === 'Path' && path === '/' ? 'Homepage without a slug' : matchTarget(value,input.value);
      result.append(el('p', {}, el('strong', {}, label + ' · ' + t(match)), ' ', el('bdi', {}, value || '—')));
    }
  }
  const notes = projectNotes(domain, url.href, status);
  const controls = el('fieldset', {class:'stack', disabled:true},
    field('Target for this URL',input), el('div', {class:'row'},
      el('button',{onclick:()=>notes.save(input.value.trim())},'Save target'),
      el('button',{onclick:()=>{input.value='';show();notes.save('');}},t('Remove'))));
  const panel = el('details', {class:'investigation-disclosure', oninput: () => { notes.changed(); show(); }},
    el('summary', {}, 'Target phrase'), el('p', {}, 'Editorial guidance only. Exact repetition is optional.'),
    controls,status,result);
  let loading = false;
  panel.addEventListener('toggle', async () => {
    if (!panel.open || loading || !controls.disabled) return;
    loading = true;
    status.textContent = 'Loading target…';
    try {
      input.value = await notes.read() || '';
      controls.disabled = false;
      status.textContent = '';
      show();
    } catch (error) { status.textContent = error.message; }
    finally { loading = false; }
  });
  return panel;
}

export function progress(items) {
  return items.filter(t => t.state === 'Completed').length + ' of ' +
    items.filter(t => t.state !== 'Not applicable').length + ' applicable completed';
}

export function checklist(domain) {
  const panel = el('details', { class:'panel tool-panel' });
  const status = el('p', { role:'status' });
  const summary = el('summary', {}, t('Manual review'));
  const body = el('div', { class:'stack' });
  const notes = projectNotes(domain, '', status);
  let items;
  let timer;
  function save() {
    clearTimeout(timer);
    timer = undefined;
    notes.save(items);
  }
  function add(topic, title) {
    items.push({topic,title,state:'Pending',priority:'Normal',reference:'',notes:''});
  }
  function draw(activeTask, activeField) {
    summary.textContent = t('Manual review') + ' · ' + progress(items);
    task.disabled = addTask.disabled = items.length >= 500;
    limit.hidden = !task.disabled;
    body.replaceChildren();
    if (!items.length) body.append(el('p', {}, 'No manual tasks yet.'),el('button',{onclick:()=>{
      add('Editorial','Verify authorship and factual claims');
      add('Editorial','Check the main search intent');
      add('Usability','Try the main conversion on mobile');
      add('Accessibility','Complete the main task using only the keyboard');
      save();draw();
    }},'Use starter checklist'));
    for (const topic of new Set(items.map(item=>item.topic))) {
      const tasks = items.filter(t=>t.topic===topic);
      body.append(el('h3',{},topic+' · '+progress(tasks)));
      for (const task of tasks) {
        const edit = el('details', {class:'stack'},el('summary',{},[t(task.priority),task.title,t(task.state)].join(' · ')));
        for (const [name,label,choices] of [['title','Task'],['topic','Topic'],['state',t('Status'),['Pending','Completed','Not applicable']],
          ['priority',t('Priority'),['High','Normal','Low']],['reference','URL or finding ID'],['notes','Review notes']]) {
          const control = choices ? el('select',{},choices.map(c=>el('option',{value:c},t(c)))) : el(name==='notes'?'textarea':'input',{maxlength:2000,dir:'auto'});
          control.value = task[name];
          if (activeTask === task && activeField === name) {
            edit.open = true;
            queueMicrotask(() => control.focus({preventScroll:true}));
          }
          control.oninput = () => {
            task[name] = control.value;
            notes.changed();
            clearTimeout(timer);
            timer = setTimeout(save, 350);
            summary.textContent = t('Manual review') + ' · ' + progress(items);
          };
          control.onchange = () => {
            if (timer !== undefined) save();
            if (name==='topic' || name==='state') draw(task, name);
            else edit.firstChild.textContent = [t(task.priority),task.title,t(task.state)].join(' · ');
          };
          edit.append(field(label,control));
        }
        edit.append(el('button',{onclick:()=>{if(confirm('Delete this task?')){items.splice(items.indexOf(task),1);save();draw();}}},'Delete task'));
        body.append(edit);
      }
    }
  }
  function download() {
    const clean = value => String(value).replace(/[\r\n]+/g,' ').replace(/[^\p{L}\p{M}\p{N} \u200c]/gu,c=>'\\'+c);
    const lines = items.map(t => {
      const link = safeAddress(t.reference);
      const reference = link ? '<' + link + '>' : clean(t.reference);
      return '- ' + [...[t.topic, t.title, t.priority, t.state].map(clean), reference, clean(t.notes)].join(' · ');
    });
    const a=el('a',{download:'manual-review.md',href:URL.createObjectURL(new Blob([['# Manual review · '+clean(domain), progress(items),'',...lines].join('\n')],{type:'text/markdown'}))});
    a.click(); setTimeout(()=>URL.revokeObjectURL(a.href),1000);
  }
  const task = el('input',{maxlength:200,dir:'auto'});
  const limit = el('p', {role:'status'}, '500 tasks reached. Delete a task to add another.');
  const addTask = el('button',{onclick:()=>{
    if (!task.value.trim()) return task.focus();
    add('General',task.value.trim()); task.value='';save();draw();
  }},'Add task');
  const editor = el('div',{class:'stack',hidden:true},el('p',{},'Saved in the local database. Manual decisions do not change findings or scores.'),
    field('New task',task),limit,el('div',{class:'row'},addTask,el('button',{onclick:download},'Export Markdown')),body);
  panel.append(summary,status,editor);
  let loading = false;
  panel.addEventListener('toggle', async () => {
    if (!panel.open || loading || items) return;
    loading = true;
    status.textContent = 'Loading tasks…';
    try {
      items = await notes.read() || [];
      draw();
      editor.hidden = false;
      status.textContent = '';
    } catch (error) { status.textContent = error.message; }
    finally { loading = false; }
  });
  return panel;
}

const rankFields = ['query','date','location','language','device','engine','range'];
export function keywordGaps(rows, reference, competitors) {
  if (!Array.isArray(rows) || rows.length>10000) throw Error('Use an array of up to 10,000 observations.');
  const groups = new Map();
  const queries = new Map();
  for (const row of rows) {
    if (!row || typeof row.domain !== 'string' || rankFields.slice(0,-1).some(key=>typeof row[key]!=='string'||!row[key].trim())
      || !Number.isInteger(row.range) || row.range<=0 || !/^\d{4}-\d{2}-\d{2}$/.test(row.date)) throw Error('Each row needs a domain, query, date, location, language, device, engine and positive ranking range.');
    const date = new Date(row.date);
    if (!Number.isFinite(date.getTime()) || date.toISOString().slice(0,10) !== row.date) throw Error('Use a valid calendar date.');
    const domain=row.domain.trim().toLowerCase();
    if (domain!==reference && !competitors.includes(domain)) continue;
    if (!queries.has(row.query)) queries.set(row.query, new Set());
    queries.get(row.query).add(domain);
    const key=JSON.stringify(rankFields.map(name=>row[name]));
    if (!groups.has(key)) groups.set(key,new Map());
    const group=groups.get(key);
    group.set(domain,group.has(domain)?{state:'duplicate'}:row);
  }
  const results=[];
  for (const [key,group] of groups) {
    const own=group.get(reference);
    const fields = JSON.parse(key);
    const absent = domain => queries.get(fields[0]).has(domain) ? 'incompatible sample' : 'missing sample';
    for (const domain of competitors) {
      const other=group.get(domain);
      if (!other && !own) continue;
      const ranked = r => {
        if (r?.state !== 'ranked' || !Number.isInteger(r.position) || r.position < 1 ||
            r.position > r.range || r.truncated || r.complete === false || !safeAddress(r.url)) return false;
        const host = new URL(r.url).hostname;
        const claimed = r.domain.trim().toLowerCase();
        return host === claimed || host.endsWith('.' + claimed);
      };
      const reason= !other ? 'Unverified competitor · '+absent(domain) : !ranked(other) ? 'Unverified competitor · '+(other.state || 'unknown') :
        own?.state==='outside' && own.complete===true && !own.truncated && own.position==null && !own.url ? 'Confirmed gap' :
        ranked(own) ? 'Both observed' : 'Unconfirmed · '+(own?.state || absent(reference));
      results.push({...Object.fromEntries(rankFields.map((name,i)=>[name,fields[i]])),domain,
        reference,referencePosition:own?.position,referenceUrl:own?.url,position:other?.position,url:other?.url,reason});
    }
  }
  return results;
}
function gapsEditor() {
  const file=el('input',{type:'file',accept:'.json'});
  const reference=el('input',{dir:'ltr',placeholder:'example.org'});
  const domains=el('input',{dir:'ltr',placeholder:'example.net, example.com'});
  const query=el('input',{dir:'auto',placeholder:t('Search queries')});
  const only=el('input',{type:'checkbox',checked:true});
  const result=el('div',{class:'stack','aria-live':'polite'});
  let rows;
  const sample={query:'seo',domain:'example.org',date:'2026-01-01',location:'US',language:'en',device:'mobile',engine:'Google',range:20,state:'outside',complete:true};
  function show() {
    try {
      if (!rows) throw Error('Select a JSON file first.');
      const own=reference.value.trim().toLowerCase();
      const others=[...new Set(domains.value.toLowerCase().split(',').map(d=>d.trim()).filter(d=>d&&d!==own))];
      if (!own || !others.length || others.length>10) throw Error('Choose a reference and 1–10 other domains.');
      const matches=keywordGaps(rows,own,others).filter(r=>(!only.checked||r.reason==='Confirmed gap')&&r.query.toLowerCase().includes(query.value.toLowerCase()));
      result.replaceChildren(el('p',{},t('Showing {shown} of {total} comparisons. Export includes all matches.', { shown: Math.min(100,matches.length), total: matches.length })),
        el('button',{onclick:()=>{
          const link=el('a',{download:'keyword-gaps.json',href:URL.createObjectURL(new Blob([JSON.stringify(matches)],{type:'application/json'}))});
          link.click();setTimeout(()=>URL.revokeObjectURL(link.href),1000);
        }},t('Export results')),
        ...matches.slice(0,100).map(r=>el('p',{},el('strong',{},r.query+' · '+t(r.reason)),el('br'),
          [r.engine,r.device,r.location,r.language,r.date,'Top '+r.range].join(' · '),el('br'),
          [own,r.referencePosition ?? '—',r.referenceUrl, r.domain,r.position ?? '—',r.url].join(' · '))));
    } catch (e) { result.textContent=t(e.message); }
  }
  file.onchange=async()=>{
    rows=undefined;
    result.textContent=t('Reading observations…');
    const input=file.files[0];
    try {
      if(!input || input.size>4*1024*1024) throw Error('Select a JSON file up to 4 MiB.');
      const parsed=JSON.parse(await input.text());
      if (input!==file.files[0]) return;
      rows=parsed; show();
    } catch { if (input===file.files[0]) result.textContent=t('Select a valid JSON file up to 4 MiB.'); }
  };
  for (const control of [reference,domains,query,only]) control.oninput=()=>result.replaceChildren();
  return el('div', { class: 'panel tool-panel stack' },
    organicReview(),
    el('div', { class: 'campaign-fields' }, field(t('Reference domain'), reference), field(t('Competitors (comma separated)'), domains)),
    field(t('Ranking observations'), file),
    el('p', { class: 'muted' }, t('Use a local JSON file with up to 10,000 rows (4 MiB). Sonjoo does not fetch rankings.')),
    el('details', {}, el('summary', {}, t('Example JSON')),
      el('p', {}, t('In this example, example.net ranks third for “seo” and example.org is outside the top 20.')),
      el('pre', { dir: 'ltr' }, JSON.stringify([sample, { ...sample, domain: 'example.net', state: 'ranked', position: 3, url: 'https://example.net/seo' }], null, 2))),
    field(t('Query contains'), query),
    el('div', { class: 'row' }, el('label', {}, only, ' ', t('Confirmed gaps only')),
      el('button', { class: 'primary', onclick: show }, t('Compare'))), result);
}

// Relative frequency is computed separately per page so longer pages do not
// outweigh short ones. Require independent support before suggesting a gap.
export function topicGaps(target, competitors, language, stop = new Set()) {
  const segmenter = new Intl.Segmenter(language, { granularity: 'word' });
  function sample(page) {
    const terms = new Map();
    let previous, size = 0;
    for (const word of segmenter.segment(page.text)) {
      if (!word.isWordLike) {
        if (word.segment.trim() || word.segment.includes('\n')) previous = null;
        continue;
      }
      size++;
      for (const start of [word.index, previous]) {
        if (start == null) continue;
        const end = word.index + word.segment.length;
        const key = page.text.slice(start, end).replace(/\s+/gu, ' ').normalize('NFC').toLocaleLowerCase(language);
        if (key.length > 80 || !/\p{L}/u.test(key) || key.split(' ').some(word => stop.has(word))) continue;
        if (!terms.has(key)) terms.set(key, { count: 0, start, end });
        terms.get(key).count++;
      }
      previous = word.index;
    }
    return { terms, size, page };
  }
  const own = sample(target);
  const others = competitors.map(sample);
  if (own.size < 10 || others.length < 2) return [];
  const topics = [];
  for (const term of new Set(others.flatMap(row => [...row.terms.keys()]))) {
    const hits = others.filter(row => row.terms.has(term));
    if (hits.length < 2) continue;
    const count = own.terms.get(term)?.count ?? 0;
    const idf = 1 + Math.log((others.length + 2) / (1 + hits.length + Number(count > 0)));
    const baseline = hits.reduce((sum, row) => sum + row.terms.get(term).count / row.size, 0) / others.length;
    const delta = (baseline - count / own.size) * idf;
    if (delta > 0) topics.push({ term, delta, missing: !count, support: hits.length });
  }
  return topics.sort((a,b) => Number(b.missing) - Number(a.missing) || b.support - a.support ||
    b.delta - a.delta || a.term.localeCompare(b.term, language)).slice(0, 30).map(topic => ({
      ...topic, sources: others.filter(row => row.terms.has(topic.term)).map(({ page, terms }) => {
        const { start, end } = terms.get(topic.term);
        return { url: page.url, position: page.position, excerpt: page.text.slice(Math.max(0, start - 60), end + 60) };
      }),
    }));
}

function organicReview() {
  const file = el('input', { type: 'file', accept: '.json' });
  const preview = el('div', { class: 'stack' });
  const status = el('p', { role: 'status' });
  const output = el('div', { class: 'stack' });
  const example = { query: 'bike care', engine: 'Google', date: '2026-01-01', device: 'mobile', location: 'US',
    language: 'en', intent: 'guide', target: { url: 'https://example.org/care' },
    results: [{ position: 1, url: 'https://example.net/bikes', intent: 'guide' },
      { position: 2, url: 'https://example.com/bikes', intent: 'guide' }] };
  file.onchange = async () => {
    preview.replaceChildren();
    output.replaceChildren();
    status.textContent = '';
    const input = file.files[0];
    if (!input) return;
    try {
      if (input.size > 4 * 1024 * 1024) throw Error('Choose a JSON file up to 4 MiB.');
      const data = JSON.parse(await input.text());
      if (input !== file.files[0]) return;
      const { target, results, query, engine, date, location, device, language, intent } = data;
      if (![query, engine, date, location, device, language, intent].every(v => typeof v === 'string' && v.trim()) ||
          !/^\d{4}-\d{2}-\d{2}$/.test(date) || new Date(date).toISOString().slice(0, 10) !== date ||
          !Array.isArray(results) || !results.length || results.length > 20 ||
          results.some(r => !Number.isInteger(r.position) || r.position < 1)) throw Error('Check search context and 1–20 organic results.');
      const lang = code => new Intl.Locale(code).language;
      const primary = lang(language);
      const words = new Intl.Segmenter(language, { granularity: 'word' });
      const pages = [target, ...results.sort((a,b) => a.position - b.position)].map((r, i) => {
        const url = new URL(r.url);
        if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw Error('Use public HTTP(S) URLs without credentials.');
        url.hash = '';
        const reason = (r.language && lang(r.language) !== primary) ? 'Different language' :
          (i || r.intent) && r.intent !== intent ? 'Different or missing intent' : '';
        const check = el('input', { type: 'checkbox', disabled: !!reason || !i, checked: !reason });
        const state = el('span', {}, reason);
        if ('html' in r && typeof r.html !== 'string') throw Error('Each html field must contain a string.');
        const imported = typeof r.html === 'string';
        const label = el('label', {}, check, i ? ' #' + r.position + ' ' : ' Target ', el('bdi', {}, url.href),
          imported ? ' · Imported HTML ' : ' · Public fetch ', state);
        return { url: url.href, host: url.hostname.replace(/^www\.|\.+$/g, ''), position: r.position, html: r.html, imported, reason, check, state, label };
      });
      const run = el('button', { type: 'button' }, t('Compare selected pages'));
      const context = [query, engine, date, location, device, language, intent].join(' · ');
      preview.replaceChildren(el('strong', {}, context), ...pages.map(row => row.label), run);
      const insufficient = 'Insufficient evidence. Include the target and two comparable sites.';
      preview.onchange = () => {
        output.replaceChildren();
        status.textContent = '';
        for (const row of pages) row.state.textContent = row.reason;
      };
      run.onclick = async () => {
        const approved = pages.filter(row => row.check.checked);
        if (!pages[0].check.checked || new Set(approved.map(row => row.host)).size < 3) {
          status.textContent = insufficient;
          return;
        }
        if (approved.some(row => !row.imported) && !confirm(t('Read robots.txt and HTML from the selected public URLs without captured HTML? No ranking service is used.'))) return;
        const domains = new Set(), texts = new Set(), samples = [];
        preview.onchange();
        run.disabled = file.disabled = true;
        for (const row of pages) row.check.disabled = true;
        try {
          for (const row of pages) {
            if (!preview.isConnected) return;
            if (row !== pages[0] && !samples.length) break;
            row.state.textContent = row.reason || (!row.check.checked ? 'Excluded' : domains.has(row.host) ? 'Duplicate domain' : '');
            if (row.state.textContent) continue;
            if (!row.imported) domains.add(row.host);
            status.textContent = 'Reading ' + row.url;
            try {
              const page = await api('/api/measurements', { method: 'POST', headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ action: 'organic-text', url: row.url, html: row.html, fetch: !row.imported }) });
              if (page.language && lang(page.language) !== primary) throw Error('Different language');
              const text = page.text.trim();
              const identity = text.replace(/\s+/gu, ' ').toLowerCase();
              if (texts.has(identity)) throw Error('Duplicate content');
              if (Array.from(words.segment(text), word => word.isWordLike).filter(Boolean).length < 10) throw Error('Insufficient text');
              texts.add(identity);
              domains.add(row.host);
              row.state.textContent = 'Included' + (page.limited ? ' · Sample limited' : '') + (!page.language ? ' · Language from import' : '');
              samples.push({ url: row.url, position: row.position, text });
            } catch (error) { row.state.textContent = error.message; }
          }
          if (samples.length < 3) {
            status.textContent = insufficient;
            return;
          }
          const stop = primary === 'en' ? new Set(await api('/workbench/stopwords.json')) : undefined;
          const topics = topicGaps(samples[0], samples.slice(1), language, stop);
          status.textContent = (samples.length - 1) + ' comparable results · ' + topics.length + ' topics shown.';
          output.replaceChildren(el('p', {}, 'Mean competitor TF-IDF minus your page, using words and two-word phrases found on at least two sites. Review relevance before editing.'),
            ...topics.map(topic => el('details', {}, el('summary', {}, topic.term + ' · ' + topic.support +
              ' sources · ' + (topic.missing ? 'Absent' : 'Lower weight') + ' · +' + topic.delta.toPrecision(3)),
              el('p', {}, 'Would a reader searching for “' + query + '” need more about “' + topic.term + '”?'),
              ...topic.sources.map(r => el('p', {}, '#' + r.position + ' ', el('bdi', {}, r.url), el('br'), el('bdi', {}, r.excerpt))))));
        } catch (error) { status.textContent = error.message; } finally {
          run.disabled = file.disabled = false;
          pages.forEach((row,i) => { row.check.disabled = !i || !!row.reason; });
        }
      };
    } catch (error) { status.textContent = error.message; }
  };
  return el('details', {}, el('summary', {}, t('Compare content with organic results')),
    el('p', {}, t('Import one search. Review URLs before fetching. Include an html string for each page to work entirely offline.')),
    el('button', { type: 'button', onclick: () => download('organic.json', JSON.stringify(example, null, 2)) }, t('Download example')),
    field(t('Organic results JSON'), file), preview, status, output);
}

const fieldCache=new Map();
export function fieldAddress(address) {
  const url = new URL(address);
  url.hash = url.search = '';
  return url.href;
}
export function clearFieldCache() {
  fieldCache.clear();
}
export async function fieldObservation(address, device, fallback, {signal, refresh} = {}) {
  const body = JSON.stringify({ url: fieldAddress(address), device, fallback });
  const hit = fieldCache.get(body);
  if (!refresh && hit && Date.now() - hit.time < 3600000) return hit;
  const data = await api('/api/crux', {method:'POST', signal, headers:{'Content-Type':'application/json'}, body});
  const result = { time: Date.now(), data };
  if (!hit && fieldCache.size >= 100) fieldCache.delete(fieldCache.keys().next().value);
  fieldCache.set(body, result);
  return result;
}
export function crux(address) {
  if (!safeAddress(address)) return null;
  const device=el('select',{},['PHONE','DESKTOP','TABLET'].map(name=>el('option',{},name)));
  const fallback=el('input',{type:'checkbox'});
  const output=el('p',{role:'status'});
  const load=el('button',{onclick:async()=>{
    load.disabled=device.disabled=fallback.disabled=true;
    output.textContent='Checking field data…';
    try {
      const result = await fieldObservation(address, device.value, fallback.checked);
      const {scope,device:form,address:measured,period,p75}=result.data;
      const date=d=>[d.year,d.month,d.day].join('-');
      const metric=(i,unit=' ms')=>p75[i]==null?t('Unavailable'):p75[i]+unit;
      output.textContent=(scope==='no-data'?'No field data for '+form:
        [scope==='origin'?'Origin fallback':t('Page'), measured, form, date(period.firstDate)+' – '+date(period.lastDate),
          'LCP '+metric(0),'INP '+metric(1),'CLS '+metric(2,'')].join(' · '))+' · Retrieved '+new Date(result.time).toLocaleString();
    } catch(error) {output.textContent=error.message;}
    finally {load.disabled=device.disabled=fallback.disabled=false;}
  }},'Request field data');
  return el('details',{class:'investigation-disclosure',oninput:()=>{output.textContent='';}},el('summary',{},'CrUX · real-user p75'),
    el('p',{},'Optional. Sends this address and device to Google using SONJOO_CRUX_API_KEY. Separate from lab scores. Cached in this tab for one hour.'),
    el('bdi',{},fieldAddress(address)),field('Device',device),el('label',{},fallback,' Try the origin if page data is unavailable'),load,output);
}

export function download(name, text) {
  const href = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }));
  el('a', { href, download: name }).click();
  setTimeout(() => URL.revokeObjectURL(href), 1000);
}

export function schemaDraft(kind, row, authors = []) {
  const article = kind === 'Article';
  const base = { '@context': 'https://schema.org', '@type': kind, url: row.finalUrl || row.url };
  if (kind === 'BreadcrumbList') return { ...base, itemListElement: ['', row.h1 || row.title || '']
    .map((name,i) => ({ '@type':'ListItem', name, position:i+1, item:i ? base.url : '' })) };
  const names = new Set(authors.map(a=>a.name).filter(Boolean));
  return { ...base, [article ? 'headline' : 'name']: ['Organization','LocalBusiness'].includes(kind) ? '' : row.h1 || row.title || '',
    description:row.metaDescription || '', ...({
      Article:{ author:names.size === 1 ? [...names][0] : '', datePublished:'' },
      Product:{ offers:[] }, LocalBusiness:{ address:'' }, Event:{ startDate:'', location:'' },
    })[kind] };
}

export function scriptBlock(value) {
  return '<script type="application/ld+json">\n' + JSON.stringify(value,null,2).replaceAll('<','\\u003c') + '\n</script>';
}

export function markupEditor(row, evidence) {
  const type = el('select', {}, ['Article','Product','Organization','LocalBusiness','Event','BreadcrumbList'].map(k=>el('option',{},k)));
  const input = el('textarea',{ rows:12, spellcheck:false, maxlength:32768 });
  const result = el('div',{role:'status'});
  const authors = evidence?.authors || [];
  const reset = () => {
    input.value = JSON.stringify(schemaDraft(type.value,row,authors), null, 2);
    result.replaceChildren();
  };
  reset();
  type.onchange = reset;
  input.oninput = () => result.replaceChildren();
  const validate = async () => {
    const draft = input.value;
    try {
      const value = JSON.parse(draft);
      if (value?.['@type'] !== type.value) throw Error('Match @type to the selected template.');
      const data = await api('/api/markup',{method:'POST', headers:{'Content-Type':'application/json'}, body:draft});
      if (input.value !== draft) return;
      const script = scriptBlock(value);
      result.replaceChildren(el('p',{},'Missing required fields · '+(data.missing.join(', ') || 'None')),
        el('p',{},'Recommended · '+(data.recommended.join(', ') || 'None')),
        el('textarea',{readonly:true,rows:10,'aria-label':'Script preview'},script),
        el('div',{class:'row'}, copyButton(()=>script), el('button',{onclick:()=>download('schema.html',script)},'Download script')));
    } catch (e) { if (draft === input.value) result.textContent = 'Cannot validate · '+e.message; }
  };
  const types = evidence?.structuredData?.types || [];
  return el('div',{class:'stack'},field('Template · changing resets the draft', type),
    el('p',{},'Suggestions use the recorded URL, H1 or title and meta description. Confirm facts before publishing. Field checks do not guarantee rich results.'),
    authors.map(a=>el('p',{},a.source+' · '+a.name)),
    new Set(authors.map(a=>a.name)).size>1 && el('strong',{},'Conflicting authors. Choose the correct author.'),
    types.length>0 && el('strong',{},'Existing entities · '+types.join(', ')+'. Check for conflicts before adding a second entity.'),
    field('Edit JSON-LD', input),el('button',{onclick:validate},'Validate and preview'),result);
}
