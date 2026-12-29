import { api, el, safeAddress } from './core.js';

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

export function matchTarget(value, target) {
  const tokens = input => Array.from(new Intl.Segmenter(undefined, { granularity: 'word' })
    .segment(input.normalize('NFC').toLowerCase()), entry => entry.isWordLike ? entry.segment : null).filter(Boolean);
  const words = tokens(value || '');
  const wanted = tokens(target);
  if (!wanted.length || !words.length) return 'Missing input';
  if (words.some((_, index) => wanted.every((part,i) => words[index+i] === part))) return 'Full phrase';
  return wanted.some(word => words.includes(word)) ? 'Partial' : 'Absent';
}

export function projectNotes(domain, url, status) {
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
      status('Unsaved changes');
    },
    save(data) {
      const current = ++edit;
      status('Saving…');
      const snapshot = structuredClone(data);
      pending = pending.then(async () => {
        try {
          revision = (await request(snapshot)).revision;
          if (current === edit) status('Saved locally.');
        } catch (error) {
          if (current === edit) status('Not saved. ' + error.message);
        }
      });
    },
  };
}

export function progress(items) {
  return items.filter(t => t.state === 'Completed').length + ' of ' +
    items.filter(t => t.state !== 'Not applicable').length + ' applicable completed';
}

export function exportReview(domain, items) {
  const clean = value => String(value).replace(/[\r\n]+/g,' ').replace(/[^\p{L}\p{M}\p{N} \u200c]/gu,c=>'\\'+c);
  const lines = items.map(t => {
    const link = safeAddress(t.reference);
    const reference = link ? '<' + link + '>' : clean(t.reference);
    return '- ' + [...[t.topic, t.title, t.priority, t.state].map(clean), reference, clean(t.notes)].join(' · ');
  });
  download('manual-review.md', ['# Manual review · ' + clean(domain), progress(items), '', ...lines].join('\n'), 'text/markdown');
}

// Keep the browser entry points usable without loading Svelte in Node consumers.
function widget(component, props) {
  const panel = document.createElement('div');
  Promise.all([import('svelte'), component]).then(([{ mount }, module]) => {
    mount(module.default, { target: panel, props });
  }).catch(error => {
    panel.setAttribute('role', 'alert');
    panel.textContent = error.message;
  });
  return panel;
}

export function targetEditor(row, context) {
  if (!safeAddress(row.url)) return null;
  return widget(import('../studio/src/library/TargetEditor.svelte'), { row, context });
}

export function checklist(domain) {
  return widget(import('../studio/src/library/Checklist.svelte'), { domain });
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
export function download(name, text, type = 'text/plain;charset=utf-8') {
  const href = URL.createObjectURL(new Blob([text], { type }));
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
