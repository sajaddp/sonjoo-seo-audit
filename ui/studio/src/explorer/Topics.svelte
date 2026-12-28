<script>
  import { tick, untrack } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import Icon from '../Icon.svelte';
  import { quantity } from './coverage.js';

  let { coverage, model, topic, select } = $props();
  const limit = 12;
  let start = $state(untrack(() => Math.floor(((topic || 1) - 1) / limit) * limit));
  let topics;

  async function move(step) {
    start += step;
    await tick();
    topics?.firstElementChild?.focus();
  }
</script>

<details class="investigation-disclosure">
  <summary><span>{t('Model and coverage')}</span><Icon name="chevronDown" size={15}/></summary>
  <div class="investigation-disclosure-body">
    <p>{model} ({coverage.languages}). {coverage.preprocessing}.</p>
    <p>{t('Threshold {threshold}. Focus compares each page with the selection average. Topics do not establish duplication or affect the score.', coverage)}</p>
    <p class="investigation-address">{t('Vector space')} · {coverage.space}</p>
  </div>
</details>
<div class="row">
  <h3>{t('Topic clusters')} · {quantity(coverage.clusters.length)}</h3>
  {#if topic}<strong>{t('Filtered to topic {topic}', { topic })}</strong>{/if}
  <button type="button" disabled={!topic} onclick={() => select()}>{t('All topics')}</button>
</div>
<p>{t('Single-member topics are isolated at this threshold.')}</p>
<div class="row" bind:this={topics}>
  {#each coverage.clusters.slice(start, start + limit) as [id, n]}
    <button type="button" aria-pressed={id === topic} onclick={() => select(id)}>
      {t('Topic {id} · {n}', { id, n })}{n === 1 ? t(' isolated') : ''}
      <meter min="0" max={coverage.measured} value={n} aria-label={t('URLs in topic {id}', { id })}></meter>
    </button>
  {/each}
  {#if coverage.clusters.length > limit}
    <button type="button" disabled={!start} onclick={() => move(-limit)}>{t('Previous topics')}</button>
    <button type="button" disabled={start + limit >= coverage.clusters.length} onclick={() => move(limit)}>{t('Next topics')}</button>
  {/if}
</div>
