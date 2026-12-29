<script lang="ts">
  import { tick } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import Icon from '../Icon.svelte';
  import Chat from './Chat.svelte';

  type Answer = { title: string; detail: string; href: string; search?: string };
  let { answer, chatSummary, ruleHref }: {
    answer: (question: string) => Answer[];
    chatSummary: (question: string) => object;
    ruleHref: (rule: { ruleId: string }) => string | null;
  } = $props();
  let ai = $state(false);
  let query = $state('');
  let question = $state('');
  let results = $state.raw<Answer[]>([]);
  let input = $state<HTMLInputElement>();
  let output = $state<HTMLDivElement>();
  const prompts = [t('What should I fix first?'), t('What was not measured?')];

  async function ask(value: string) {
    question = value.trim();
    results = question ? answer(question) : [];
    query = '';
    input?.focus({preventScroll: true});
    await tick();
    if (question) output?.querySelector('a')?.scrollIntoView({block: 'nearest'});
  }
</script>

<div class="row justify-between mb-2">
  <strong>{t(ai ? 'Ask Sonjoo' : 'Local search · No AI')}</strong>
  <button type="button" class="inline-action" id={ai ? 'ask-sonjoo' : undefined} onclick={() => ai = !ai}>
    <Icon name={ai ? 'search' : 'spark'} size={16}/>{t(ai ? 'Search this report' : 'Ask AI')}
  </button>
</div>
<Chat active={ai} {chatSummary} {ruleHref}/>
{#if !ai}
  <form class="ask-field" role="search" aria-label={t('Search this report')} onsubmit={event => {
    event.preventDefault();
    void ask(query);
  }}>
    <input id="ask-sonjoo" type="search" autocomplete="off" dir={query ? "auto" : undefined} bind:this={input}
      placeholder={t('Search findings')} aria-label={t('Search this report')} maxlength="200" bind:value={query}/>
    <button class="icon-button" disabled={!query.trim()} aria-label={t('Search')}><Icon name="search"/></button>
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
        <a href={result.href} data-search={result.search}><strong dir="auto">{result.title}</strong>
          {#if result.detail}<span dir="auto">{result.detail}</span>{/if}
        </a>
      {:else}
        <p>{t('No matching results.')} <a href="#report-findings">{t('Review all checks')}</a></p>
      {/each}
    {/if}
  </div>
{/if}
