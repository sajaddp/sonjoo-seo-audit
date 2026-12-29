<script lang="ts">
  import { tick } from 'svelte';
  import { t } from '../../../workbench/locale.js';

  type Answer = { title: string; detail: string; href: string };
  let { answer }: { answer: (question: string) => Answer[] } = $props();
  let query = $state('');
  let question = $state('');
  let results = $state.raw<Answer[]>([]);
  let input: HTMLInputElement;
  let output: HTMLDivElement;
  const prompts = [t('What should I fix first?'), t('What was not measured?')];

  async function ask(value: string) {
    question = value.trim();
    results = question ? answer(question) : [];
    query = '';
    input.focus({preventScroll: true});
    await tick();
    if (question) output.scrollIntoView({block: 'nearest'});
  }
</script>

<form class="studio-ask" aria-label={t('Ask Sonjoo')} onsubmit={event => {
  event.preventDefault();
  void ask(query);
}}>
  <input id="ask-sonjoo" type="text" autocomplete="off" dir={query ? "auto" : undefined} bind:this={input}
    placeholder={t('Ask about this audit…')} aria-label={t('Ask about this audit…')}
    maxlength="200" bind:value={query} />
  <div class="ask-actions flex items-center justify-between gap-2">
    <strong>{t('Ask Sonjoo')}</strong>
    <small class="muted">{t('Local search · This audit only')}</small>
    <button class="icon-button" disabled={!query.trim()} aria-label={t('Ask Sonjoo')}>
      <svg width="20" height="20" viewBox="0 0 20 20" fill="none" stroke="currentColor"
           stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M10 17V3M4 9l6-6 6 6"/>
      </svg>
    </button>
  </div>
</form>
<div class="ask-options flex flex-wrap gap-2">
  {#each prompts as prompt}
    <button type="button" onclick={() => ask(prompt)}>{prompt}</button>
  {/each}
</div>
<div class="ask-response" aria-live="polite" bind:this={output}>
  {#if question}
    <div class="flex items-center justify-between gap-2">
      <strong dir="auto">{question}</strong>
      <button type="button" class="inline-action" onclick={() => ask('')}>{t('Clear')}</button>
    </div>
    {#each results as result}
      <a href={result.href}><strong dir="auto">{result.title}</strong>
        {#if result.detail}<span dir="auto">{result.detail}</span>{/if}
      </a>
    {:else}
      <p>{t('No matching results.')} <a href="#report-findings">{t('Review all checks')}</a></p>
    {/each}
  {/if}
</div>
