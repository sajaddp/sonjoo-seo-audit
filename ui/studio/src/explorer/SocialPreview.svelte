<script>
  import { onMount, untrack } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import { download } from '../../../workbench/tools.js';
  import { t } from '../../../workbench/locale.js';
  import { safeAddress } from '../../../workbench/core.js';
  import { archivedImage } from '../../../workbench/replay.js';

  let props = $props();
  const { row, openGraph, descriptionLimit = 500, platform, captures, close } = untrack(()=>props);
  const tags = row.socialMeta;
  const archived = new SvelteMap();
  let dialog, output, editor;
  let network = $state(platform === 'twitter' ? 'X' : 'Facebook');
  let copied = $state(false), copyFailed = $state(false), timer;
  const groups = {
    'Open Graph': ['og:title', 'og:description', 'og:image', 'og:type', 'og:url'],
    'X Card': ['twitter:card', 'twitter:title', 'twitter:description', 'twitter:image'],
    'Page metadata': ['title', 'description', 'canonical', 'robots'],
    'Mobile': ['viewport', 'theme-color', 'mobile-web-app-capable', 'apple-mobile-web-app-capable', 'apple-mobile-web-app-title'],
  };

  function markup(key, value) {
    const escaped = value.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
    if (key === 'title') return `<title>${escaped}</title>`;
    if (key === 'canonical') return `<link rel="canonical" href="${escaped}">`;
    return `<meta ${key.startsWith('og:') ? 'property' : 'name'}="${key}" content="${escaped}">`;
  }

  const declarations = row.canonicalEvidence?.sources?.map(s =>
    s.source + ' · ' + (s.destination || 'Invalid') + (s.queryRedacted ? ' (query hidden)' : ''));
  const observed = { title: row.title, description: row.metaDescription, canonical: row.canonical };

  function field(key) {
    const tag = tags?.[key];
    const images = key === 'og:image';
    const multiple = images ? [tag?.value, ...(tag?.alternatives ?? [tag?.other])]
      .filter(Boolean).map(url => url.replace(/[\r\n]/g, ' ')).join('\n') : null;
    const recorded = multiple ?? tag?.value ?? observed[key] ?? '';
    const existing = key === 'title' ? row.contentStats?.titles : key === 'description' ? row.contentStats?.descriptions : 0;
    const conflict = !images && tag?.other != null;
    const clipped = tag?.clipped || row.contentStats?.[key] > recorded.length || (key === 'title' && recorded.length >= 300) || (key === 'description' && recorded.length >= descriptionLimit);
    const manual = existing > 1 || conflict || clipped || ['canonical', 'robots'].includes(key);
    const evidence = key === 'canonical' && declarations?.length ? t('Review declarations') + ' · ' + declarations.join(' / ') :
      key === 'canonical' && tags?.canonicalSources ? t('Review declarations') + ' · ' + tags.canonicalSources.join(' / ') :
      existing > 1 ? t('Multiple declarations · enter a replacement') :
      conflict ? `${t('Conflict')} · ${recorded} / ${tag.other}` :
      clipped ? t('Possibly clipped · enter the full value') :
      recorded ? `${t('Recorded')} · ${tag?.source ?? key}${manual ? ' · ' + recorded : ''}` :
        tag ? t('Empty tag') : tags ? t('No recorded value') : t('Not measured');
    const replace = Boolean(existing || tag || recorded || key === 'canonical' && declarations?.length);
    return { initial:manual?'':recorded, evidence, replace };
  }
  const fields = Object.fromEntries(Object.values(groups).flat().map(key=>[key,field(key)]));
  const initial = () => Object.fromEntries(Object.entries(fields).map(([key,item])=>[key,item.initial]));
  const defaults = () => ({'Open Graph':true,'X Card':true});
  let values = $state(initial());
  let checked = $state(defaults());
  const generated = $derived.by(()=>{
    const html = [], omitted = [];
    for (const [group, keys] of Object.entries(groups)) {
      if (!checked[group]) continue;
      for (const key of keys) {
        const lines = key === 'og:image' ? values[key].split('\n') : [values[key]];
        for (const raw of lines) {
          const value = raw.trim();
          if (!value) continue;
          if ((key.endsWith(':image') || key === 'og:url' || key === 'canonical') &&
            (!safeAddress(value) || !/^https?:\/\//i.test(value) || /\s/.test(value))) {
            omitted.push(key);
            continue;
          }
          html.push(markup(key, value));
        }
      }
    }
    return { text:html.join('\n'), omitted };
  });
  const x = $derived(network==='X');
  const preview = $derived.by(()=>{
    const sources = [];
    function read(name) {
      let key = (x ? 'twitter:' : 'og:') + name;
      const fallback = x && name!=='card' && !tags?.[key] && !values[key].trim() && values['og:'+name].trim();
      if (fallback) key = 'og:'+name;
      const origin = values[key] !== fields[key].initial ? t('Edited locally') : fields[key].evidence;
      sources.push({name,key,origin,fallback});
      return name==='image' ? values[key].trim().split('\n')[0] : values[key].trim();
    }
    const title = read('title'), description = read('description'), image = read('image'), type = read(x?'card':'type');
    const address = x ? row.url : read('url');
    return { sources,title,description,image,type,host:safeAddress(address)?new URL(address).hostname:t('No valid og:url') };
  });
  const small = $derived(x && preview.type==='summary');
  function select(value) {
    network = value;
    editor.children[0].open = value!=='X';
    editor.children[1].open = value==='X';
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(generated.text);
      copied = true;
      clearTimeout(timer);
      timer = setTimeout(()=>copied=false,1800);
    } catch { output.select(); copyFailed=true; }
  }
  onMount(()=>{
    dialog.showModal();
    // Only observed URLs are eligible for local archive lookup.
    if (captures) for (const tag of [tags?.['og:image'],tags?.['twitter:image']]) {
      if (!tag?.value || tag.clipped || archived.has(tag.value)) continue;
      archived.set(tag.value,null);
      archivedImage(captures,tag.relative || tag.value).catch(()=>null).then(image=>{
        if (image && dialog.open) archived.set(tag.value,image);
      });
    }
    return ()=>clearTimeout(timer);
  });
</script>

<dialog class="social-editor" aria-labelledby="social-heading" onclose={close} bind:this={dialog} oninput={()=>{copyFailed=copied=false;}}>
  <div class="stack">
    <div class="row social-header"><h2 id="social-heading">{t('Social preview & HTML')}</h2>
      <button type="button" onclick={()=>dialog.close()}>{t('Close')}</button>
    </div>
    <bdi class="muted">{row.url}</bdi>
    <div class="social-layout">
      <div class="stack">
        <div class="row">
          <select aria-label={t('Preview platform')} value={network} onchange={event=>select(event.currentTarget.value)}>
            <option>Facebook</option><option>LinkedIn</option><option>X</option>
          </select>
          <button type="button" onclick={()=>{values=initial();checked=defaults();copyFailed=copied=false;}}>{t('Reset edits')}</button>
        </div>
        <p class="muted">{t('Estimated layout and clipping. Images stay offline. Edits are discarded on close.')}</p>
        <div class="social-card" data-layout={small?'square':network}>
          <div class="social-image">
            {#if archived.get(preview.image)}<img src={archived.get(preview.image).src} alt={t('Archived social preview')}/>
            {:else}
              <span>{t(preview.image?'Image not captured':'No image')}</span>
              <small>{small?'1:1 crop':x?'2:1 crop':'1.91:1 crop'}</small>
              {#if preview.image}<bdi>{preview.image}</bdi>{/if}
            {/if}
          </div>
          <div class="social-copy"><small class="social-host">{preview.host}</small>
            <strong dir="auto">{preview.title || t('No title')}</strong><p dir="auto">{preview.description || t('No description')}</p>
          </div>
        </div>
        <div class="muted social-sources">
          {#each preview.sources as source}
            <div><b>{source.name} · </b>{source.fallback?t('Fallback')+' · ':''}{source.key} · {source.origin}</div>
          {/each}
          {#if x && !['summary','summary_large_image'].includes(preview.type)}
            <div>{t('Showing a sample large layout. The recorded card type has no matching preview.')}</div>
          {/if}
        </div>
        <button type="button" onclick={()=>{const first=editor.firstElementChild;first.open=true;first.querySelector('summary').focus();}}>{t('Review Open Graph markup')}</button>
      </div>
      <div class="stack" bind:this={editor}>
        {#each Object.entries(groups) as [group,keys]}
          <details open={group===(platform==='twitter'?'X Card':'Open Graph')}>
            <summary>{t(group)}</summary>
            <div class="stack">
              {#if group==='Open Graph'}<p class="muted">{t('Recorded markup · ')}{openGraph}</p>{/if}
              {#if group==='Page metadata'}<p class="muted">{t('Review HTML and HTTP headers before choosing a canonical or robots directive. Both start blank.')}</p>{/if}
              {#each keys as key}
                {const id = $derived('draft-'+key.replace(':','-'))}
                <div class="field"><label for={id}>{key}{key==='og:image'?t(' (one URL per line)'):''}</label>
                  {#if key==='og:image' || key.endsWith('description') || key.endsWith('title')}
                    <textarea {id} dir="auto" rows="2" maxlength={key==='og:image'?8192:2048} bind:value={values[key]}
                      placeholder={key==='og:image'?t('One absolute image URL per line'):undefined}></textarea>
                  {:else}<input {id} dir="auto" maxlength="2048" bind:value={values[key]}/>{/if}
                  <small class="muted">{values[key]!==fields[key].initial?t('Edited locally')+' · ':''}{fields[key].evidence}{fields[key].replace?' · '+t('Replace the existing {key} tag if included',{key}):''}</small>
                </div>
              {/each}
            </div>
          </details>
        {/each}
      </div>
    </div>
    <h3>{t('HTML preview')}</h3>
    <div class="row">{#each Object.keys(groups) as group}<label><input type="checkbox" bind:checked={checked[group]}/> {t(group)}</label>{/each}</div>
    <p class="muted">{t('Replace matching tags in the head. Blank fields and inferred fallbacks are omitted. Review all values before publishing.')}</p>
    <textarea readonly dir="ltr" rows="7" aria-label={t('HTML preview')} spellcheck="false" bind:this={output} value={generated.text}></textarea>
    <p role="status" class="muted">{copyFailed?t('HTML selected. Use your keyboard to copy it.'):generated.omitted.length?'Omitted invalid or relative URLs. Use absolute HTTP(S) URLs for '+generated.omitted.join(', ')+'.':''}</p>
    <div class="row"><button type="button" onclick={copy} disabled={!generated.text}>{t(copied?'Copied':'Copy HTML')}</button>
      <button type="button" onclick={()=>download('metadata.html',generated.text)} disabled={!generated.text}>{t('Download HTML')}</button>
    </div>
  </div>
</dialog>
