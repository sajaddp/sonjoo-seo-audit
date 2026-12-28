<script>
  import { onMount } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { setupRequest } from './providers.js';
  import ReviewOutput from './ReviewOutput.svelte';

  let { audit } = $props();
  let host, timer, task;
  let latest = $state.raw();
  let expanded = $state(false);
  let error = $state('');
  let running = $derived(latest?.state === 'running');

  function poll(ms, stop) {
    timer = setTimeout(() => { if (host?.isConnected) refresh(stop); }, ms);
  }

  async function refresh(stop = false) {
    clearTimeout(timer);
    task?.abort();
    const controller = task = new AbortController();
    try {
      const result = await setupRequest('audit-review', { audit, cancel: stop }, controller.signal);
      if (controller.signal.aborted) return;
      latest = result;
      error = '';
      if (running) poll(1800);
    } catch (failure) {
      if (controller.signal.aborted) return;
      error = failure.message;
      poll(3000, stop);
    }
  }

  onMount(() => {
    refresh();
    return () => { clearTimeout(timer); task?.abort(); };
  });
</script>

<div class="stack" bind:this={host}>
  {#if latest === null}
    <small class="muted">{t('The AI review is no longer in this session.')}</small>
  {:else}
    <div class="row">
      <span role="status">{error || (latest ? t('AI review · {state} · {count} results', { state: latest.state, count: latest.results.length }) : t('Loading…'))}</span>
      {#if running || error}
        <button class="button lib-small-button" type="button" onclick={() => refresh(true)}>{t('Cancel review')}</button>
      {/if}
    </div>
    <details bind:open={expanded}>
      <summary>{latest ? t('Review details · {excluded} excluded · Duplicates {duplicates} · {failed} failed · {unassessed} unassessed · {budgetExhausted} over budget', latest) : t('AI content review')}</summary>
      {#if expanded && latest}<ReviewOutput data={latest}/>{/if}
    </details>
  {/if}
</div>
