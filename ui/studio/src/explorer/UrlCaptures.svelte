<script>
  import { onMount } from 'svelte';
  import { confirmDeletion } from '../Confirm.svelte';
  import { api } from '../../../workbench/core.js';
  import Replay from '../start/Replay.svelte';
  import { t } from '../../../workbench/locale.js';

  let { base, url } = $props();
  const labels = { 'http-html': 'HTTP HTML', 'desktop-dom': 'Desktop DOM', 'mobile-dom': 'Mobile DOM',
    'desktop-png': 'Desktop screenshot', 'mobile-png': 'Mobile screenshot' };
  let endpoint = $derived(base + '/captures');
  let status = $state(t('Reading local captures…'));
  let data = $state.raw(null);
  let preview = $state.raw(null);
  let replaying = $state(false);
  let task;
  const file = item => endpoint + '?item=' + encodeURIComponent(item.id);

  onMount(() => {
    task = new AbortController();
    api(endpoint + '?' + new URLSearchParams({ url }), { signal: task.signal }).then(result => {
      data = result;
      status = result ? '' : t('No private captures retained.');
    }).catch(error => { status = error.message; });
    return () => task.abort();
  });

  async function inspect(item) {
    task.abort();
    const controller = task = new AbortController();
    status = '';
    preview = null;
    try {
      const response = await fetch(file(item), { cache: 'no-store', signal: controller.signal });
      if (!response.ok) throw Error(t('This capture is no longer available.'));
      const result = item.kind.endsWith('-png')
        ? { src: file(item), alt: t(labels[item.kind] ?? item.kind) } : { text: await response.text() };
      if (!controller.signal.aborted) preview = result;
    } catch (error) {
      if (!controller.signal.aborted) status = error.message;
    }
  }

  function remove() {
    confirmDeletion(t('Delete all private captures for this audit?'),
      t('This removes private captures for every page in this audit. Report text samples and downloaded exports remain.'),
      t('Delete captures'), async () => {
        await api(endpoint, { method: 'DELETE' });
        task.abort();
        data = preview = null;
        status = t('Private captures deleted.');
      });
  }
</script>

<div class="investigation-stack">
  {#if data}
    <p>{t('{used} of {budget} bytes used. {omitted} records omitted. Files can contain sensitive data. Unlisted sources were not captured.', data)}</p>
    <div><button type="button" onclick={() => replaying = true}>{t('Replay crawl')}</button></div>
    {#if replaying}<Replay {endpoint} initial={url} close={() => replaying = false}/>{/if}
    {#if data.warc}
      <a href={endpoint + '?export=warc'} download>{t('Export crawl WARC')}</a>
      <a href={endpoint + '?export=wacz'} download>{t('Export crawl WACZ')}</a>
    {/if}
    {#each data.items as item}
      {const name = $derived(t(labels[item.kind] ?? item.kind))}
      <div>
        {name} · {item.state} · {item.observed}
        {#if item.state === 'saved'}
          <button type="button" onclick={() => inspect(item)}>{t('Inspect {name}', { name })}</button>
          <a href={file(item) + '&download=1'} download>{t('Export ')}{name}</a>
        {/if}
      </div>
    {/each}
    {#if preview?.src}<img src={preview.src} alt={preview.alt} width="480"/>
    {:else if preview}<pre>{preview.text}</pre>{/if}
    <details class="capture-management">
      <summary>{t('Manage captures for this audit')}</summary>
      <p>{t('Deleting captures removes private files for every page in this audit. Text samples and downloaded exports remain.')}</p>
      <button type="button" class="danger" onclick={remove}>{t('Delete all captures for this audit')}</button>
    </details>
  {/if}
  <p role="status">{status}</p>
</div>
