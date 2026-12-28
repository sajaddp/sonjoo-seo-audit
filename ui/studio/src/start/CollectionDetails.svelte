<script>
  import { t } from '../../../workbench/locale.js';
  let { evidence } = $props();
  const pacing = $derived(evidence.pacing);

  function describe(value) {
    if (typeof value === 'string') return value;
    return Object.entries(value ?? {}).map(([key, item]) =>
      key.replace(/([A-Z])/g, ' $1').toLowerCase() + ' ' + (Array.isArray(item) ? item.join(' → ') : item)).join(' · ');
  }
</script>

<div>
  <p>{[evidence.maxPages && 'Page budget ' + evidence.maxPages, evidence.stopReason?.replaceAll('-', ' '),
    evidence.httpStatus && 'HTTP ' + evidence.httpStatus].filter(Boolean).join(' · ')}</p>
  {#if pacing}<p>{t('Latest pacing change ·')} {pacing.host} · {pacing.state} · {pacing.reason.replaceAll('-', ' ')} {t('· Host concurrency')} {pacing.hostConcurrency}</p>{/if}
  {#if evidence.coverage}<p>{describe(evidence.coverage)}</p>{/if}
  {#if evidence.nextAction}<p>{evidence.nextAction}</p>{/if}
  {#each Object.entries(evidence.samples ?? {}) as [kind, sample]}
    <p>{[kind, sample.url, describe(sample.observed), sample.nextAction].filter(Boolean).join(' · ')}</p>
  {/each}
</div>
