<script>
  import { tick } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { accountName, providers, setupRequest } from '../explorer/providers.js';

  let { active, chatSummary, ruleHref } = $props();
  let connection = $state.raw(null);
  let external = $derived(connection && !['ollama', 'lmstudio'].includes(connection.provider));
  let history = $state.raw([]);
  let draft = $state('');
  let consent = $state(false);
  let cleared = $state(false);
  let busy = $state(false);
  let error = $state('');
  let input = $state(), log = $state(), controller;

  $effect(() => {
    if (!active) return;
    controller = new AbortController();
    refresh();
    return () => controller.abort();
  });

  async function refresh() {
    const { signal } = controller;
    cleared = false;
    busy = true;
    consent = false;
    error = '';
    try {
      const next = await setupRequest('prompt-status', {}, signal);
      if (signal.aborted) return;
      if (connection?.connectionId !== next?.connectionId || connection?.model !== next?.model) {
        history = [];
        draft = '';
      }
      connection = next;
    } catch (failure) {
      if (!signal.aborted) {
        connection = null;
        error = failure.message;
      }
    } finally {
      if (!signal.aborted) busy = false;
    }
  }

  function clearChat() {
    history = [];
    consent = false;
    error = '';
    cleared = true;
    input?.focus();
  }

  async function send(event) {
    event.preventDefault();
    const question = draft.trim();
    if (!question || busy || !connection?.model || (external && !consent)) return;
    const { signal } = controller;
    const { provider, model, connectionId, ratePerMillion } = connection;
    cleared = false;
    busy = true;
    consent = false;
    error = '';
    try {
      const { answer } = await setupRequest('report-chat', {
        provider, model, connectionId, ratePerMillion, question,
        consent: external ? provider + '/' + model : null,
        summary: chatSummary(question), previous: history.at(-1),
      }, signal);
      if (signal.aborted) return;
      history = [...history.slice(-5), { question, answer }];
      draft = '';
      await tick();
      if (log) log.scrollTop = log.scrollHeight;
    } catch (failure) {
      if (!signal.aborted) error = failure.message;
    } finally {
      if (!signal.aborted) {
        busy = false;
        input?.focus({ preventScroll: true });
      }
    }
  }
</script>

{#if active}
  <div class="grid grid-cols-1 gap-2">
    {#if connection?.model}
      <div class="row justify-between text-sm">
        <bdi dir="ltr">{connection.chatgpt ? accountName(connection.chatgpt.index) : providers[connection.provider][0]} · {connection.model}</bdi>
        {#if history.length}
          <button type="button" class="inline-action" disabled={busy} onclick={clearChat}>{t('Clear chat')}</button>
        {/if}
      </div>
      <div class="ask-history" role="log" aria-label={t('Ask Sonjoo')} bind:this={log}>
        {#each history as turn}
          <strong class="block" dir="auto">{turn.question}</strong>
          <p dir="auto">{#each turn.answer.split(/(\b[a-z0-9]+(?:-[a-z0-9]+)+\b)/) as part, index}
            {const href = $derived(index % 2 && ruleHref({ ruleId: part }))}
            {#if href}<a {href} dir="ltr">{part}</a>{:else}{part}{/if}
          {/each}</p>
        {/each}
      </div>
      <form class="grid grid-cols-1 gap-2" onsubmit={send}>
        <div class="ask-field">
          <input bind:this={input} autocomplete="off" maxlength="400" dir={draft ? 'auto' : undefined}
            aria-label={t('Ask about this audit…')} placeholder={t('Ask about this audit…')}
            bind:value={draft} readonly={busy} oninput={() => consent = false}/>
          <button class="primary" disabled={busy || !draft.trim() || (external && !consent)}>{t('Send')}</button>
        </div>
        {#if external}
          <label class="flex items-start gap-2 text-sm">
            <input type="checkbox" class="mt-1" required bind:checked={consent} disabled={busy || !draft.trim()}/>
            <span>{t('Send this question, a summary of checks and the last exchange to this provider.')}
              {#if connection.ratePerMillion}
                {t('Estimated limit per message: ${amount}', { amount: (connection.ratePerMillion * 0.016).toFixed(3) })}
              {:else}
                {t('Uses your ChatGPT plan.')}
              {/if}
            </span>
          </label>
        {:else}
          <p class="muted text-sm">{t('The local model uses a summary of checks and the last exchange.')}</p>
        {/if}
      </form>
    {:else if !busy}
      <p>{t('Connect a model to ask questions about this report.')}</p>
    {/if}
    {#if busy}<p role="status">{t('Loading…')}</p>{/if}
    {#if cleared}<span class="sr-only" role="status">{t('Chat cleared.')}</span>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#if !busy && (error || !connection?.model)}
      <div class="row">
        <a href="/settings#ai" target="_blank" rel="noopener noreferrer">{t('AI settings')}</a>
        <button type="button" onclick={refresh}>{t('Refresh connection')}</button>
      </div>
    {/if}
  </div>
{/if}
