<script>
  import { t } from '../../../workbench/locale.js';
  import { historyScoreNote, minimumScore } from '../../../workbench/core.js';
  let { audit, value } = $props();
  const minimum = $derived(minimumScore(audit));
  const note = $derived(historyScoreNote(audit, true));
</script>
{#if minimum != null}<span><bdi dir="ltr">{minimum} / 100</bdi>{t(' minimum')}</span>
{:else if note}<span>{note}</span>
{:else if Number.isFinite(value)}<span class="lib-score" dir="ltr"><strong>{value}</strong><small> / 100</small></span>
{:else}{t('No score')}{/if}
