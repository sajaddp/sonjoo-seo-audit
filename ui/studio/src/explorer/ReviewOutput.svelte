<script>
  import { t } from '../../../workbench/locale.js';
  import { download } from '../../../workbench/tools.js';

  let { data } = $props();
  let plan = $derived(data.plan);
  const states = {
    supported: 'Model observation', review: 'Needs human review', insufficient: 'Insufficient evidence',
    not_applicable: 'Not applicable', unassessed: 'Unassessed',
  };
</script>

<section class="stack">
  <div class="row">
    <h3><bdi dir="ltr">{plan.provider} / {plan.model}</bdi></h3>
    <button type="button" onclick={() => download('content-review.json', JSON.stringify(data, null, 2))}>{t('Download review JSON')}</button>
  </div>
  <small>
    {t('Preset version')} {data.presetVersion} · {t('Reserved tokens')} {data.reservedTokens} ·
    {#if plan.provider === 'chatgpt'}
      <a href="https://chatgpt.com/settings/usage" target="_blank" rel="noopener noreferrer">{t('Manage ChatGPT usage')}</a>
    {:else}
      <bdi dir="ltr">${(data.reservedCents / 100).toFixed(2)}</bdi>
    {/if}
  </small>
  {#each data.results as page}
    <section class="stack">
      <h4 dir="ltr">{page.url}</h4>
      <small>{page.source}{page.origin ? ' · ' + page.origin : ''}{page.limited ? t(' · Truncated sample') : ''}</small>
      {#if page.outputTruncated}<p>{t('Model output was cut off. Shorten the questions and try again.')}</p>{/if}
      {#if page.error}<p role="alert">{t(page.error)}</p>{/if}
      {#each page.observations as row}
        <div>
          <strong dir="auto">{plan.questions[row.id - 1]}</strong> · {t(states[row.state])}
          {#if row.answer}<p dir="auto">{row.answer}</p>{/if}
          {#if row.excerpt}<blockquote dir="auto">{row.excerpt}</blockquote>{/if}
        </div>
      {/each}
    </section>
  {/each}
</section>
