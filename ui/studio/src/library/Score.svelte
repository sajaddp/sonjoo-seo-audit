<script>
  import { t } from '../../../workbench/locale.js';
  import { historyScoreNote } from '../../../workbench/core.js';
  let { audit, value } = $props();
  const note = $derived(historyScoreNote(audit, true));
</script>
{#if note}<span>{note}</span>
{:else if Number.isFinite(value)}<span class="lib-score" dir="ltr"><strong>{value}</strong><small> / 100</small></span>
{:else}{t('No score')}{/if}
