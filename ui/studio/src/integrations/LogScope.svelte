<script>
  import { t } from '../../../workbench/locale.js';
  let { provenance } = $props();
  const sources = $derived(provenance.projectSources.filter(s => s.policy && s.policy !== 'default'));
</script>

{#if sources.length || provenance.mixedPolicies}
  <details open={provenance.mixedPolicies}>
    <summary>{t(provenance.mixedPolicies ? 'Different import filters apply. Compare periods with care.' : 'Import filters applied')}</summary>
    {#each sources as s}
      <p>{[t('Source') + ' ' + s.id, s.bot, t('{count} excluded', { count: s.excluded }), s.ignoreQueryKeys && t('Grouped without {keys}', { keys: s.ignoreQueryKeys.join(', ') }), s.policy].filter(Boolean).join(' · ')}</p>
    {/each}
    <p>{t('URL coverage uses exact requests. To change grouping or restore excluded events, reimport the original files into a new project.')}</p>
  </details>
{/if}
