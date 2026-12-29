<script>
  import { tick, untrack } from 'svelte';
  import { t, isolateLtr } from '../../../workbench/locale.js';
  import { count, observation, sectionMessage } from '../../../workbench/url-detail.js';

  let { initial, label, empty, load, start = 0, limit = 25, initialOffset = start, children } = $props();
  let current = $state.raw(untrack(() => initial));
  let offset = $state(untrack(() => initialOffset));
  let pending = $state(false);
  let error = $state('');
  let retryOffset;
  let content, previous, next, retry;
  let values = $derived(current.items ?? []);
  let total = $derived(current.total ?? values.length);
  let canPage = $derived(load && current.state === 'measured' && total > 0);

  async function change(to) {
    if (pending || !load) return;
    pending = true;
    const focused = document.activeElement;
    error = '';
    try {
      const result = to === initialOffset ? initial : await load(to, limit);
      if (!content?.isConnected) return;
      current = observation(result);
      offset = to;
      await tick();
      if ((focused === next && next.disabled || focused === previous && previous.disabled || focused === retry)
          && [focused, document.body].includes(document.activeElement)) content.focus();
    } catch (failure) {
      retryOffset = to;
      error = failure.message || t('This part of the report could not be loaded.');
    } finally { pending = false; }
  }
</script>

<div class="url-detail-paged-section">
  <div class="url-detail-page-content" tabindex="-1" bind:this={content}>
    {#if values.length}
      {#key offset}{@render children(values)}{/key}
    {:else}
      <p class="url-detail-note">{sectionMessage(current, empty)}</p>
    {/if}
  </div>
  <nav class="url-detail-pagination" aria-label={t('{label} pages', { label })} aria-busy={pending}
    hidden={!canPage || (offset === start && offset + values.length >= total)}>
    <button type="button" bind:this={previous} disabled={offset <= start} onclick={() => change(Math.max(start, offset - limit))}>{t('Previous')}</button>
    <p class="url-detail-page-status" role="status">
      {#if pending}{t('Loading…')}
      {:else if total && values.length}
        {t('{range} of {count}', { range: isolateLtr(count(offset + 1) + '–' + count(offset + values.length)), count: count(total) })}
      {/if}
    </p>
    <button type="button" bind:this={next} disabled={!values.length || offset + values.length >= total} onclick={() => change(offset + values.length)}>{t('Next')}</button>
  </nav>
  <div class="row url-detail-page-failure" hidden={!error}>
    <p role="status">{error}</p>
    <button type="button" bind:this={retry} onclick={() => change(retryOffset)}>{t('Retry')}</button>
  </div>
</div>
