<script>
  import { onMount, getAbortSignal } from 'svelte';
  import { api } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { pageView } from './captures.js';
  import TaskCheck from './TaskCheck.svelte';

  let { endpoint, initial, close } = $props();
  const sources = { 'desktop-dom': 'Desktop DOM', 'mobile-dom': 'Mobile DOM', 'http-html': 'Original HTML' };
  const task = { title: '', requirements: '' };
  let dialog, closeButton;
  let history = $state([]);
  let url = $state('');
  let offset = $state(0);
  let preferred = $state('desktop-dom');
  let data = $state.raw(null);
  let error = $state('');
  let files = $state.raw(null);
  let fileOffset = $state(0);
  let fileError = $state(false);
  let request;

  const file = item => endpoint + (item.kind.startsWith('warc-') ? '?resource=' : '?item=') + item.id;
  const saved = $derived(data?.items.filter(item => item.state === 'saved') ?? []);
  const retained = kind => saved.find(item => item.kind === kind && item.url === url)
    ?? saved.find(item => item.kind === kind && item.documentUrl === url);
  const versions = $derived(Object.keys(sources).map(retained).filter(Boolean));
  const page = $derived(versions.find(item => item.kind === preferred) ?? versions[0]);
  const device = $derived(page?.kind === 'mobile-dom' ? 'mobile' : 'desktop');
  const shot = $derived(retained(device + '-png') ?? retained('desktop-png') ?? retained('mobile-png'));
  const preview = $derived(page && url && readPage(page, url, saved, device, getAbortSignal()));

  async function readPage(page, address, items, device, signal) {
    const response = await fetch(file(page), { cache: 'no-store', signal });
    if (!response.ok) throw Error('Captured page unavailable.');
    const html = await response.text();
    signal.throwIfAborted();
    const assets = new Map();
    for (const item of items) {
      if (item.kind.startsWith('warc-') && (!assets.has(item.url) || item.kind === 'warc-' + device)) assets.set(item.url, item);
    }
    const base = page.documentUrl || address;
    return { html, base, ...pageView(html, base, assets, file) };
  }

  function open(target) {
    if (url) history.push(url);
    show(target);
  }

  async function show(target = '') {
    request?.abort();
    request = new AbortController();
    const { signal } = request;
    url = target;
    data = files = null;
    fileOffset = 0;
    fileError = false;
    error = '';
    closeButton.focus();
    dialog.scrollTop = 0;
    try {
      const query = new URLSearchParams({ replay: '1', ...(url ? { url } : { offset }) });
      const response = await api(endpoint + '?' + query, { signal });
      if (!signal.aborted) data = files = response;
    } catch (failure) {
      if (!signal.aborted) error = 'Could not open this capture. ' + failure.message;
    }
  }

  async function loadFiles(next) {
    const { signal } = request;
    fileOffset = next;
    fileError = false;
    files = null;
    try {
      const params = new URLSearchParams({ replay: '1', url, offset: next });
      const batch = await api(endpoint + '?' + params, { signal });
      if (!signal.aborted) files = batch;
    } catch {
      if (!signal.aborted) fileError = true;
    }
  }

  onMount(() => {
    dialog.showModal();
    show(initial);
    return () => request?.abort();
  });
</script>

{#snippet observed(value)}
  <time datetime={value} title={value}>{value.replace(/T(.*?)(?:\.\d+)?Z$/, ' $1 UTC')}</time>
{/snippet}
{#snippet content(nodes)}
  {#each nodes as node}
    {#if node.text != null}{node.text}
    {:else if node.tag === 'img'}<img src={node.src} alt={node.alt} loading="lazy" />
    {:else if node.tag === 'unavailable'}<span class="muted">{t('[Image unavailable]')}</span>
    {:else if node.target}<button type="button" onclick={() => open(node.target)}>{@render content(node.children)}</button>
    {:else if node.tag === 'br'}<br />
    {:else if node.tag === 'hr'}<hr />
    {:else}<svelte:element this={node.tag}>{@render content(node.children)}</svelte:element>{/if}
  {/each}
{/snippet}

<dialog class="crawl-replay" aria-label={t('Archived crawl')} bind:this={dialog} data-url={url} onclose={close}>
  <div class="row"><h2>{t('Archived crawl')}</h2><button type="button" bind:this={closeButton} onclick={() => dialog.close()}>{t('Close')}</button></div>
  <p role="status">{error || (data ? 'Offline preview · ' + data.omitted + ' omitted capture events. Scripts and site styles are disabled.' : 'Reading saved captures…')}</p>
  <div class="row" hidden={!url}>
    <button type="button" hidden={!history.length} onclick={() => show(history.pop())}>{t('Back')}</button>
    <button type="button" onclick={() => { history = []; show(); }}>{t('All pages')}</button>
  </div>
  <div class="stack">
    {#if data && !url}
      {#each data.items as item}
        <button type="button" onclick={() => open(item.url)}>{item.url}</button>
        <small>{@render observed(item.observed)} · {item.state}</small>
      {:else}{t('No pages were retained.')}{/each}
      {#if offset > 0}<button type="button" onclick={() => { offset -= 100; show(); }}>{t('Previous pages')}</button>{/if}
      {#if data.more}<button type="button" onclick={() => { offset += 100; show(); }}>{t('Next pages')}</button>{/if}
    {:else if data}
      <h3>{url}</h3>
      {#if versions.length > 1}
        <label class="row">{t('Page source')}
          <select aria-label={t('Page source')} value={page.kind} onchange={event => preferred = event.currentTarget.value}>
            {#each versions as item}<option value={item.kind}>{sources[item.kind]}</option>{/each}
          </select>
        </label>
      {/if}
      {#if shot}
        <div><details>
          <summary>{shot.kind === 'mobile-png' ? 'Mobile' : 'Desktop'} {t('screenshot ·')} {@render observed(shot.observed)}</summary>
          <img src={file(shot)} alt={t('Captured viewport')} loading="lazy" />
        </details></div>
      {/if}
      {#if data.more}<p>{t('The preview uses the first 100 captures. Other images may be available in the file list.')}</p>{/if}
      <details>
        <summary>{t('Captured files and gaps')}</summary>
        <div>
          {#if fileError}
            {t('Could not read files.')} <button type="button" onclick={() => loadFiles(fileOffset)}>{t('Retry')}</button>
          {:else if !files}{t('Reading captured files…')}
          {:else}
            {#if fileOffset}<button type="button" onclick={() => loadFiles(fileOffset - 100)}>{t('Previous files')}</button>{/if}
            {#if files.more}<button type="button" onclick={() => loadFiles(fileOffset + 100)}>{t('Next files')}</button>{/if}
            {#each files.items as item}
              {const label = $derived([item.kind, item.url, item.mediaType, item.status, item.state, item.observed].filter(Boolean).join(' · '))}
              <p>{#if item.state === 'saved'}<a href={file(item) + '&download=1'} download>{label}</a>{:else}{label}{/if}</p>
            {/each}
          {/if}
        </div>
      </details>
      <div class="stack">
        {#if !page}
          <p>{t('Page unavailable in this crawl. No live request was made.')}</p>
        {:else}
          <p class="muted">{sources[page.kind]}{page.status ? ' · HTTP ' + page.status : ''} · {@render observed(page.observed)}</p>
          {#await preview}
            <p aria-busy="true">{t('Reading saved captures…')}</p>
          {:then capture}
            <TaskCheck html={capture.html} url={capture.base} incomplete={data.omitted > 0 || data.more} {task} />
            <div class="stack">
              {#if capture.limited}<p>{t('The preview reached its display limit.')}</p>{/if}
              {#if capture.missing.length}
                <details>
                  <summary>{capture.missing.length}{capture.missing.length === 1 ? ' unavailable image' : ' unavailable images'}</summary>
                  {#each capture.missing as missing}<p>{missing}</p>{/each}
                </details>
              {/if}
              <article class="replay-content" aria-label={t('Archived page')}>{@render content(capture.children)}</article>
            </div>
          {:catch failure}<p role="alert">{failure.message}</p>{/await}
        {/if}
      </div>
    {/if}
  </div>
</dialog>
