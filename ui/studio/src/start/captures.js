const readable = new Set('article section main header footer aside nav div p h1 h2 h3 h4 h5 h6 span blockquote pre code strong em b i small ul ol li dl dt dd figure figcaption br hr table thead tbody tr th td'.split(' '));
const suppressed = new Set('head title script style link meta noscript iframe object embed template svg math input textarea select'.split(' '));

export function address(value, base) {
  try {
    const url = new URL(value, base);
    url.hash = '';
    if (['http:', 'https:'].includes(url.protocol) && !url.username && !url.password) return url.href;
  } catch { /* Invalid archived address. */ }
}

export const isImage = item => /^image\/(png|jpeg|gif|webp)\b/i.test(item?.mediaType);

// Template contents are inert. Rebuild only allowlisted text structure, never
// transfer source nodes, attributes, handlers, styles, or remote URLs to the DOM.
export function pageView(html, base, assets, file) {
  const template = document.createElement('template');
  template.innerHTML = html;
  const declared = template.content.querySelector('base[href]')?.getAttribute('href');
  if (declared) base = address(declared, base) ?? base;
  let remaining = 12000;
  const missing = new Set();
  function project(source, depth) {
    const children = [];
    let named = false;
    for (const node of source.childNodes) {
      if (--remaining < 0 || depth > 64) { remaining = -1; break; }
      if (node.nodeType === Node.TEXT_NODE) {
        children.push({ text: node.data });
        named ||= !!node.data.trim();
        continue;
      }
      const tag = node.localName;
      if (!tag || suppressed.has(tag) || node.hidden) continue;
      if (tag === 'img') {
        const url = address(node.getAttribute('src') ?? '', base);
        const item = assets.get(url);
        if (isImage(item)) {
          const alt = node.getAttribute('alt') ?? '';
          children.push({ tag, src: file(item), alt });
          named ||= !!alt.trim();
        } else {
          children.push({ tag: 'unavailable' });
          missing.add(url ?? 'Unknown image URL');
        }
        continue;
      }
      const target = tag === 'a' && node.hasAttribute('href') && address(node.getAttribute('href'), base);
      const content = project(node, depth + 1);
      if (target && !content.named) content.children.push({ text: target });
      named ||= content.named || !!target;
      children.push({ tag: readable.has(tag) ? tag : 'span', target, children: content.children });
    }
    return { children, named };
  }
  const { children } = project(template.content, 0);
  return { children, limited: remaining < 0, missing: [...missing] };
}

export function checkRequirements(html, url, incomplete, title, expected) {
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
  const requirements=expected.split('\n').map(s=>s.trim()).filter(Boolean);
  if (!title.trim() || !requirements.length || requirements.length>30) {
    return { error: 'Enter a task name and 1–30 requirements.' };
  }
  // Exclude hidden content from text matches without removing accessible label references.
  const visible = root.cloneNode(true);
  visible.querySelectorAll('title,[hidden],[aria-hidden=true i],[inert]').forEach(node=>node.remove());
  visible.querySelectorAll('br,p,li,div,section,article,h1,h2,h3,h4,h5,h6,td,th').forEach(node=>{node.before(' ');node.after(' ');});
  const capturedText = normalize(visible.textContent);
  let count=0;
  const evidence=requirements.map(line=>{
    const match=line.match(/^(text|button|link|field):\s*(.+)$/i);
    if (!match) return 'Invalid requirement · ' + line;
    const kind=match[1].toLowerCase();
    const [wanted,href]=kind==='link'?match[2].split('|').map(normalize):[normalize(match[2])];
    const selector={button:'button,[role=button],input[type=submit],input[type=button],input[type=image]',link:'a[href]',field:'input:not([type=hidden],[type=button],[type=image],[type=submit],[type=reset]),textarea,select'}[kind];
    if (!wanted || kind === 'link' && (!href || !resolve(href))) return 'Invalid requirement · ' + line;
    const found=selector ? Array.from(root.querySelectorAll(selector)).some(node=>
      !node.closest('[hidden],[aria-hidden=true i],[inert]') && name(node)===wanted &&
      (kind!=='link'||(href && resolve(href) && resolve(node.getAttribute('href'))===resolve(href)))) :
      capturedText.includes(wanted);
    if (found) count++;
    return (found ? 'Present' : incomplete ? 'Unknown · capture gaps' : 'Missing in capture') + ' · ' + line;
  });
  return { count, evidence };
}
