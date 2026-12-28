<script>
  import { safeAddress, affectedReach, sharedTarget } from '../../workbench/core.js';
  import { t } from '../../workbench/locale.js';
  import Icon from './Icon.svelte';
  let { fix } = $props();
  const cause = $derived(sharedTarget(fix));
  const paths = $derived(fix.affectedUrlExamples?.slice(0,3));
  const path = value=>safeAddress(value)?new URL(value).pathname:value;
</script>
{#if cause?.url && paths?.length}
  <div class="link-map">
    <div class="source-paths">
      {#each paths as value}<span title={value}><Icon name="reports" size={15}/><bdi dir="ltr">{path(value)}</bdi></span>{/each}
    </div>
    <div class="link-target" title={cause.url}><strong>{cause.finalUrl?t('Redirect'):'HTTP '+cause.statusCode}</strong><bdi dir="ltr">{path(cause.url)}</bdi></div>
    <small class="muted">{affectedReach(fix)}</small>
  </div>
{/if}
