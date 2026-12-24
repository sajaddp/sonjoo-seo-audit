import { api, el, safeAddress } from './core.js';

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
      status.textContent = 'Copied';
    } catch { status.textContent = 'Clipboard unavailable. Select the text and copy manually.'; }
  } }, 'Copy'), status);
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
  const destination = el('input', { type: 'url', placeholder: 'https://example.com/' });
  const inputs = tags.map(() => el('input', { dir: 'auto' }));
  const accept = el('input', { type: 'checkbox' });
  const existing = el('div', { class: 'stack' });
  const preview = el('textarea', { readonly: true, rows: 3 });
  const status = el('p', { role: 'status' });
  const copy = copyButton(() => preview.value);
  function update(event) {
    if (event?.target === destination) accept.checked = false;
    const result = campaign(destination.value.trim(), Object.fromEntries(tags.map((tag,i) => [tag, inputs[i].value])), accept.checked);
    existing.hidden = !result.existing?.length;
    existing.firstChild.textContent = result.existing?.join(' · ') || '';
    preview.value = result.url || '';
    copy.hidden = !result.url;
    status.textContent = result.error || '';
  }
  existing.append(el('p'), el('label', {}, accept, ' Replace existing campaign fields, including empty optional fields'));
  update();
  return el('section', { class: 'panel stack', oninput: update },
    el('h2', {}, 'UTM link builder'), field('Destination', destination), existing,
    ['Source', 'Medium', 'Campaign name', 'Term (optional)', 'Content (optional)'].map((label,i) => field(label, inputs[i])),
    status, field('Campaign URL', preview), copy);
}

export function renderTools(main) {
  main.replaceChildren(el('h1', {}, 'SEO tools'), builder(), draftEditor());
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
  return el('details', { class: 'investigation-disclosure', oninput: update },
    el('summary', {}, 'Search result preview'),
    el('section', { class: 'stack' }, el('p', {}, 'Approximation only. Search engines may rewrite both fields for each query.'),
      field('Layout', mode), preview, field('Proposed title', title), field('Proposed description', description),
      el('div', { class: 'row' }, copyButton(() => [title.value, description.value].join('\n')),
        el('button', { type: 'button', onclick: reset }, 'Reset draft')),
      el('p', {}, 'Recorded title · ', el('bdi', {}, row.title || 'Missing')),
      el('p', {}, 'Recorded description · ', el('bdi', {}, row.metaDescription || 'Missing'))));
}

function draftEditor() {
  const language = el('select', {}, ...[['en','English'],['fa','Persian'],['und','Other']].map(([value,label]) => el('option',{value},label)));
  const text = el('textarea', { dir: 'auto', rows: 8, maxlength: 32000, autocomplete: 'off' });
  const result = el('div', { class: 'stack', 'aria-live': 'polite' });
  let revision = 0;
  async function analyze() {
    const current = ++revision;
    result.textContent = 'Analyzing…';
    try {
      const report = await api('/api/draft', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ text: text.value, language: language.value }) });
      if (current !== revision) return;
      result.replaceChildren(el('h3', {}, report.words + ' words · ' + language.selectedOptions[0].textContent),
        report.checks.map(check => el('p', {}, check.message)),
        el('p', {}, 'Top phrases · share of all same-length word sequences. Select a phrase to see the first occurrence.'),
        report.groups.map(({total,items},i) => el('details', {}, el('summary', {}, ['Words','Bigrams','Trigrams'][i] + ' · ' + total),
          items.map(item => el('button', { type:'button', dir:'auto', onclick: () => {
            text.focus(); text.setSelectionRange(item.start, item.end);
          } }, item.example + ' · ' + item.count + ' · ' + (100 * item.count / total).toFixed(2) + '%')))));
    } catch (error) { if (current === revision) result.textContent = error.message; }
  }
  return el('details', { class: 'panel stack', oninput: () => { revision++; result.replaceChildren(); } },
    el('summary', {}, 'Draft content analysis'), el('p', {}, 'Processed by your local Sonjoo server. No audit or saved draft.'),
    field('Language', language), field('Draft text', text), el('button', { onclick: analyze }, 'Analyze draft'), result);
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

export function targetEditor(row, context) {
  if (!safeAddress(row.url)) return null;
  const url = new URL(row.url);
  const domain = context?.audit?.domain || new URL(context?.result?.url || row.url).hostname;
  const key = 'sonjoo.target.' + JSON.stringify([domain, url.href]);
  const input = el('input', { maxlength: 180, dir: 'auto', autocomplete: 'off' });
  const result = el('div', { class: 'stack', 'aria-live':'polite' });
  const status = el('span', { role:'status' });
  let path = url.pathname;
  try { path = decodeURIComponent(path); } catch { /* Retain malformed paths as recorded. */ }
  function show() {
    result.replaceChildren();
    if (!input.value.trim()) return;
    for (const [label,value] of [['Title',row.title],['Meta description',row.metaDescription],['H1',row.h1],['Path',path]]) {
      const match = label === 'Path' && path === '/' ? 'Homepage without a slug' : matchTarget(value,input.value);
      result.append(el('p', {}, el('strong', {}, label + ' · ' + match), ' ', el('bdi', {}, value || '—')));
    }
  }
  try { input.value = localStorage.getItem(key) || ''; } catch { status.textContent = 'Browser storage unavailable.'; }
  show();
  function save() {
    try {
      if (input.value.trim()) localStorage.setItem(key, input.value.trim());
      else localStorage.removeItem(key);
      status.textContent = input.value.trim() ? 'Saved in this browser' : 'Removed';
    } catch { status.textContent = 'Could not save to browser storage.'; }
    show();
  }
  return el('details', { class:'investigation-disclosure', oninput: () => { status.textContent = ''; show(); } },
    el('summary', {}, 'Target phrase'), el('p', {}, 'Editorial guidance only. Exact repetition is optional.'),
    field('Target for this URL',input), el('div', {class:'row'}, el('button',{onclick:save},'Save target'),
      el('button',{onclick:()=>{input.value='';save();}},'Remove'), status),result);
}

export function progress(items) {
  return items.filter(t => t.state === 'Completed').length + ' of ' +
    items.filter(t => t.state !== 'Not applicable').length + ' applicable completed';
}

export function checklist(domain) {
  const key = 'sonjoo.review.' + domain;
  const panel = el('details', { class:'panel stack' });
  const status = el('p', { role:'status' });
  const summary = el('summary');
  const body = el('div', { class:'stack' });
  let items;
  try { items = JSON.parse(localStorage.getItem(key) || '[]'); if (!Array.isArray(items)) throw Error(); }
  catch { return el('p', {}, 'Cannot read the manual review list from this browser.'); }
  function save() {
    try { localStorage.setItem(key,JSON.stringify(items)); status.textContent = 'Saved in this browser.'; }
    catch { status.textContent = 'Could not save. Export Markdown before leaving.'; }
  }
  function add(topic, title) {
    items.push({topic,title,state:'Pending',priority:'Normal',reference:'',notes:''});
  }
  function draw() {
    summary.textContent = 'Manual review · ' + progress(items);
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
        const edit = el('details', {class:'stack'},el('summary',{},[task.priority,task.title,task.state].join(' · ')));
        for (const [name,label,choices] of [['title','Task'],['topic','Topic'],['state','Status',['Pending','Completed','Not applicable']],
          ['priority','Priority',['High','Normal','Low']],['reference','URL or finding ID'],['notes','Review notes']]) {
          const control = choices ? el('select',{},choices.map(c=>el('option',{},c))) : el(name==='notes'?'textarea':'input',{maxlength:2000,dir:'auto'});
          control.value = task[name];
          control.oninput = () => {
            task[name] = control.value;
            save();
            summary.textContent = 'Manual review · ' + progress(items);
          };
          control.onchange = () => {
            if (name==='topic' || name==='state') draw();
            else edit.firstChild.textContent = [task.priority,task.title,task.state].join(' · ');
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
    const lines = items.map(t=>'- '+[t.topic,t.title,t.priority,t.state,t.reference,t.notes].map(clean).join(' · '));
    const a=el('a',{download:'manual-review.md',href:URL.createObjectURL(new Blob([['# Manual review · '+clean(domain), progress(items),'',...lines].join('\n')],{type:'text/markdown'}))});
    a.click(); setTimeout(()=>URL.revokeObjectURL(a.href),1000);
  }
  const task = el('input',{maxlength:200,dir:'auto'});
  panel.append(summary,el('p',{},'Stored in this browser only. Manual decisions do not change findings or scores.'),
    field('New task',task),el('div',{class:'row'},el('button',{onclick:()=>{
      if (!task.value.trim()) return task.focus();
      add('General',task.value.trim()); task.value='';save();draw();
    }},'Add task'),el('button',{onclick:download},'Export Markdown')),status,body);
  draw();
  return panel;
}
