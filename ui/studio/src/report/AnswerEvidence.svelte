<script>
  import { safeAddress } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';

  let { answer } = $props();
  const status = $derived({
    'answer-found': t('Answer passage found'), inconclusive: t('Inconclusive'), unavailable: t('Unavailable'),
  }[answer.state]);
  const page = $derived(answer.evidenceUrl || answer.pageUrl);
</script>

{#snippet address(value)}
  {const url = $derived(safeAddress(value))}
  {#if url}<a href={url} dir="ltr" rel="noopener noreferrer" target="_blank">{value}</a>
  {:else}<span>{value || '—'}</span>{/if}
{/snippet}

<section class="report-summary-block report-answer">
  <h3>{t('Local answer check (AEO)')}</h3>
  <dl class="report-small-facts">
    {#if answer.question}<div><dt>{t('Question')}</dt><dd>{answer.question}</dd></div>{/if}
    {#if status}<div><dt>{t('Result')}</dt><dd>{status}</dd></div>{/if}
    {#if page}<div><dt>{t('Page')}</dt><dd>{@render address(page)}</dd></div>{/if}
  </dl>
  {#if answer.passage}<blockquote>{answer.passage}</blockquote>{/if}
  {#if answer.reason}<p>{answer.reason}</p>{/if}
  {#if answer.missing?.length}<p class="muted">{t('Missing terms')} · {answer.missing.join(', ')}</p>{/if}
  {#if answer.sources?.length}
    <h4>{t('Sources in the passage')}</h4>
    <ul>
      {#each answer.sources as source}
        <li>{source.label ? source.label + ' · ' : ''}{@render address(source.url)}</li>
      {/each}
    </ul>
  {/if}
  {#if answer.method}<p class="muted">{answer.method}</p>{/if}
</section>
