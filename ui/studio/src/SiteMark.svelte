<script lang="ts">
  import { siteIdentity } from '../../workbench/core.js';
  let { value }: { value: string } = $props();
  const mark = $derived(siteIdentity(value));
</script>

<span class="site-mark" aria-hidden="true" data-color={mark.color}>{mark.initial}</span>
