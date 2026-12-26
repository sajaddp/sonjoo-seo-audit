import { t } from './locale.js';
import { api, el } from './core.js';

const action = (label, onclick) => el('button', { type: 'button', onclick }, label);
const sources = { 'desktop-dom': 'Desktop DOM', 'mobile-dom': 'Mobile DOM', 'http-html': 'Original HTML' };
const observed = value => el('time', { datetime: value, title: value }, value.replace(/T(.*?)(?:\.\d+)?Z$/, ' $1 UTC'));
const readable = new Set('article section main header footer aside nav div p h1 h2 h3 h4 h5 h6 span blockquote pre code strong em b i small ul ol li dl dt dd figure figcaption br hr table thead tbody tr th td'.split(' '));
const suppressed = new Set('head title script style link meta noscript iframe object embed template svg math input textarea select'.split(' '));

function address(value, base) {
  try {
    const url = new URL(value, base);
    url.hash = '';
    if (['http:', 'https:'].includes(url.protocol) && !url.username && !url.password) return url.href;
  } catch { /* Invalid archived address. */ }
}

const isImage = item => /^image\/(png|jpeg|gif|webp)\b/i.test(item?.mediaType);

export async function archivedImage(endpoint, value) {
  const url = address(value);
  if (!url) return;
  const { items } = await api(endpoint + '?' + new URLSearchParams({ replay: 1, url }));
  const item = items.find(entry => entry.url === url && entry.state === 'saved' && entry.kind.startsWith('warc-') && isImage(entry));
  if (!item) return;
  const image = el('img', { src: endpoint + '?resource=' + item.id, alt: 'Archived social image' });
  await image.decode();
  return image;
}

// Template contents are inert. Rebuild only allowlisted text structure, never
// transfer source nodes, attributes, handlers, styles, or remote URLs to the DOM.
function pageView(html, base, assets, open, file) {
  const template = document.createElement('template');
  template.innerHTML = html;
  const declared = template.content.querySelector('base[href]')?.getAttribute('href');
  if (declared) base = address(declared, base) ?? base;
  let remaining = 12000;
  const missing = new Set();
  const view = el('article', { class: 'replay-content', 'aria-label': 'Archived page' });
  function project(source, parent, depth) {
    for (const node of source.childNodes) {
      if (--remaining < 0 || depth > 64) { remaining = -1; return; }
      if (node.nodeType === Node.TEXT_NODE) { parent.append(node.data); continue; }
      const tag = node.localName;
      if (!tag || suppressed.has(tag) || node.hidden) continue;
      if (tag === 'img') {
        const url = address(node.getAttribute('src') ?? '', base);
        const item = assets.get(url);
        if (isImage(item)) {
          parent.append(el('img', { src: file(item), alt: node.getAttribute('alt') ?? '', loading: 'lazy' }));
        } else {
          parent.append(el('span', { class: 'muted' }, '[Image unavailable]'));
          missing.add(url ?? 'Unknown image URL');
        }
        continue;
      }
      const target = tag === 'a' && node.hasAttribute('href') && address(node.getAttribute('href'), base);
      if (target) {
        const link = action('', () => open(target));
        project(node, link, depth + 1);
        if (!link.textContent.trim() && !link.querySelector('img[alt]:not([alt=""])')) link.append(target);
        parent.append(link);
      } else {
        const container = el(readable.has(tag) ? tag : 'span');
        parent.append(container);
        project(node, container, depth + 1);
      }
    }
  }
  project(template.content, view, 0);
  return el('div', { class: 'stack' }, remaining < 0 && el('p', {}, 'The preview reached its display limit.'),
    missing.size > 0 && el('details', {}, el('summary', {}, missing.size + (missing.size === 1 ? ' unavailable image' : ' unavailable images')),
      [...missing].map(url => el('p', {}, url))), view);
}

export function replayButton(endpoint, initial) {
  return action('Replay crawl', () => {
    const title = el('h2', {}, 'Archived crawl');
    const status = el('p', { role: 'status' });
    const body = el('div', { class: 'stack' });
    const history = [];
    const task = { title: "", requirements: "" };
    let request;
    let offset = 0;
    let preferred = 'desktop-dom';
    const back = action(t('Back'), () => show(history.pop()));
    const pages = action('All pages', () => { history.length = 0; show(); });
    const navigation = el('div', { class: 'row' }, back, pages);
    const close = action(t('Close'), () => dialog.close());
    const dialog = el('dialog', { class: 'crawl-replay', 'aria-label': 'Archived crawl' },
      el('div', { class: 'row' }, title, close), status, navigation, body);
    dialog.onclose = () => { request?.abort(); dialog.remove(); };
    document.body.append(dialog);
    dialog.showModal();
    const file = item => endpoint + (item.kind.startsWith('warc-') ? '?resource=' : '?item=') + item.id;
    function open(url) {
      if (dialog.dataset.url) history.push(dialog.dataset.url);
      show(url);
    }
    async function show(url) {
      request?.abort();
      request = new AbortController();
      const { signal } = request;
      dialog.dataset.url = url ?? '';
      navigation.hidden = !url;
      back.hidden = !history.length;
      body.replaceChildren();
      status.textContent = 'Reading saved captures…';
      close.focus();
      dialog.scrollTop = 0;
      try {
        const query = new URLSearchParams({ replay: '1', ...(url ? { url } : { offset }) });
        const data = await api(endpoint + '?' + query, { signal });
        if (signal.aborted) return;
        const { items, more, omitted } = data;
        status.textContent = `Offline preview · ${omitted} omitted capture events. Scripts and site styles are disabled.`;
        if (!url) {
          if (!items.length) body.append('No pages were retained.');
          for (const item of items) {
            body.append(action(item.url, () => open(item.url)), el('small', {}, observed(item.observed), ' · ' + item.state));
          }
          if (offset > 0) body.append(action('Previous pages', () => { offset -= 100; show(); }));
          if (more) body.append(action('Next pages', () => { offset += 100; show(); }));
          return;
        }
        const saved = items.filter(item => item.state === 'saved');
        const retained = kind => saved.find(item => item.kind === kind && item.url === url)
          ?? saved.find(item => item.kind === kind && item.documentUrl === url);
        const versions = Object.keys(sources).map(retained).filter(Boolean);
        body.append(el('h3', {}, url));
        const source = el('select', { 'aria-label': 'Page source' }, versions.map(item =>
          el('option', { value: item.kind, selected: item.kind === preferred }, sources[item.kind])));
        if (versions.length > 1) body.append(el('label', { class: 'row' }, 'Page source', source));
        const screenshot = el('div');
        body.append(screenshot);
        const files = el('details', {}, el('summary', {}, 'Captured files and gaps'));
        const rows = el('div');
        files.append(rows);
        function renderFiles(batch, start) {
          const loadFiles = async next => {
            const params = new URLSearchParams({ replay: '1', url, offset: next });
            rows.replaceChildren('Reading captured files…');
            try {
              const nextBatch = await api(endpoint + '?' + params, { signal });
              if (!signal.aborted) renderFiles(nextBatch, next);
            } catch (error) {
              if (!signal.aborted) rows.replaceChildren('Could not read files. ', action(t('Retry'), () => loadFiles(next)));
            }
          };
          rows.replaceChildren();
          if (start) rows.append(action('Previous files', () => loadFiles(start - 100)));
          if (batch.more) rows.append(action('Next files', () => loadFiles(start + 100)));
          for (const item of batch.items) {
            const label = [item.kind, item.url, item.mediaType, item.status, item.state, item.observed].filter(Boolean).join(' · ');
            rows.append(el('p', {}, item.state === 'saved' ? el('a', { href: file(item) + '&download=1', download: true }, label) : label));
          }
        }
        renderFiles(data, 0);
        if (more) body.append(el('p', {}, 'The preview uses the first 100 captures. Other images may be available in the file list.'));
        body.append(files);
        const preview = el('div', { class: 'stack' });
        body.append(preview);
        async function render() {
          const page = versions.find(item => item.kind === source.value);
          const device = page?.kind === 'mobile-dom' ? 'mobile' : 'desktop';
          const shot = retained(device + '-png') ?? retained('desktop-png') ?? retained('mobile-png');
          screenshot.replaceChildren();
          if (shot) screenshot.append(el('details', {}, el('summary', {},
            (shot.kind === 'mobile-png' ? 'Mobile' : 'Desktop') + ' screenshot · ', observed(shot.observed)),
          el('img', { src: file(shot), alt: 'Captured viewport', loading: 'lazy' })));
          screenshot.hidden = !shot;
          if (!page) {
            preview.replaceChildren(el('p', {}, 'Page unavailable in this crawl. No live request was made.'));
            return;
          }
          const info = el('p', { class: 'muted' }, sources[page.kind], page.status && ' · HTTP ' + page.status,
            ' · ', observed(page.observed));
          preview.replaceChildren(info);
          preview.setAttribute('aria-busy', 'true');
          try {
            const response = await fetch(file(page), { cache: 'no-store', signal });
            if (!response.ok) throw Error('Captured page unavailable.');
            const html = await response.text();
            if (signal.aborted || !preview.contains(info)) return;
            const assets = new Map();
            for (const item of saved) {
              if (item.kind.startsWith('warc-') && (!assets.has(item.url) || item.kind === 'warc-' + device)) assets.set(item.url, item);
            }
            preview.append(taskCheck(html, page.documentUrl || url, omitted > 0 || more, task));
            preview.append(pageView(html, page.documentUrl || url, assets, open, file));
          } catch (error) {
            if (!signal.aborted && preview.contains(info)) preview.append(el('p', { role: 'alert' }, error.message));
          } finally {
            if (preview.contains(info)) preview.removeAttribute('aria-busy');
          }
        }
        source.onchange = () => { preferred = source.value; render(); };
        await render();
      } catch (error) {
        if (!signal.aborted) status.textContent = 'Could not open this capture. ' + error.message;
      }
    }
    show(initial);
  });
}

export function taskCheck(html, url, incomplete, task = {}) {
  const title = el('input',{placeholder:'Contact form','aria-label':'Task name'});
  const expected = el('textarea',{rows:5,'aria-label':'Requirements',placeholder:'Text: Contact\nLink: Book | /booking\nField: Email\nButton: Send'});
  title.value = task.title || '';
  expected.value = task.requirements || '';
  const result = el('div',{'aria-live':'polite'});
  function check() {
    const template=document.createElement('template');
    template.innerHTML=html;
    const root=template.content;
    root.querySelectorAll('script,style,noscript,template').forEach(node=>node.remove());
    const normalize=s=>(s||'').trim().replace(/\s+/gu,' ').normalize('NFC');
    // Detached template fragments do not expose control.labels consistently.
    const labelsById = new Map();
    for (const label of root.querySelectorAll('label[for]')) {
      const id = label.getAttribute('for');
      if (!id) continue;
      if (!labelsById.has(id)) labelsById.set(id, []);
      labelsById.get(id).push(label.textContent);
    }
    function name(node) {
      const byId = node.getAttribute('aria-labelledby')?.trim().split(/\s+/)
        .map(id => root.getElementById(id)?.textContent).join(' ');
      const labels = labelsById.get(node.id)?.join(' ') || node.closest('label:not([for])')?.textContent;
      return normalize(byId) || normalize(node.getAttribute('aria-label')) || normalize(labels)
        || (node.matches('input[type=submit],input[type=button]') ? normalize(node.value) : '')
        || (node.matches('input[type=image]') ? normalize(node.alt) : '')
        || (node.matches('a,button,[role=button]') ? normalize(node.textContent) || normalize(node.querySelector('img')?.alt) : '')
        || normalize(node.getAttribute('title'));
    }
    function resolve(href) {
      try { return new URL(href,new URL(root.querySelector('base[href]')?.getAttribute('href') || url,url)).href; }
      catch { return null; }
    }
    const requirements=expected.value.split('\n').map(s=>s.trim()).filter(Boolean);
    if (!title.value.trim() || !requirements.length || requirements.length>30) {
      result.textContent='Enter a task name and 1–30 requirements.'; return;
    }
    // Exclude hidden content from text matches without removing accessible label references.
    const visible = root.cloneNode(true);
    visible.querySelectorAll('title,[hidden],[aria-hidden=true i],[inert]').forEach(node=>node.remove());
    visible.querySelectorAll('br,p,li,div,section,article,h1,h2,h3,h4,h5,h6,td,th').forEach(node=>{node.before(' ');node.after(' ');});
    const capturedText = normalize(visible.textContent);
    let count=0;
    const evidence=requirements.map(line=>{
      const match=line.match(/^(text|button|link|field):\s*(.+)$/i);
      if (!match) return el('li',{},'Invalid requirement · '+line);
      const kind=match[1].toLowerCase();
      const [wanted,href]=kind==='link'?match[2].split('|').map(normalize):[normalize(match[2])];
      const selector={button:'button,[role=button],input[type=submit],input[type=button],input[type=image]',link:'a[href]',field:'input:not([type=hidden],[type=button],[type=image],[type=submit],[type=reset]),textarea,select'}[kind];
      if (!wanted || kind === 'link' && (!href || !resolve(href))) return el('li',{},'Invalid requirement · '+line);
      const found=selector ? Array.from(root.querySelectorAll(selector)).some(node=>
        !node.closest('[hidden],[aria-hidden=true i],[inert]') && name(node)===wanted &&
        (kind!=='link'||(href && resolve(href) && resolve(node.getAttribute('href'))===resolve(href)))) :
        capturedText.includes(wanted);
      if (found) count++;
      return el('li',{},(found?'Present':incomplete?'Unknown · capture gaps':'Missing in capture')+' · '+line);
    });
    result.replaceChildren(el('strong',{},title.value+' · '+count+' of '+requirements.length+' present'),el('ul',{},evidence));
  }
  return el('details',{class:'stack',open:Boolean(task.title || task.requirements),oninput:()=>{
    task.title = title.value;
    task.requirements = expected.value;
    result.replaceChildren();
  }},el('summary',{},'Check task requirements'),
    el('p',{},'Check the same task on another page or source in this replay. The task is cleared when you close replay. No links or forms are activated. Matches do not prove the task works.'),
    el('label',{class:'field'},'Task name',title),el('label',{class:'field'},'One per line · Text, Link (name | URL), Field or Button',expected),
    action('Check captured page',check),result);
}
