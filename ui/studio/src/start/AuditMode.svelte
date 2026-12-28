<script lang="ts">
  import { t } from '../../../workbench/locale.js';
  import Icon from "../Icon.svelte";

  let { modes, selected = $bindable() }: { modes: string[][]; selected: string } = $props();
</script>

<fieldset class="run-modes">
  <legend class="sr-only">{t('Audit mode')}</legend>
  {#each modes as [id, label, hint]}
    <label class="run-mode" title={hint}>
      <input type="radio" name="audit-mode" value={id} aria-label={label} aria-describedby={'audit-mode-' + id + '-hint'} bind:group={selected} />
      <span class="mode-icon"><Icon name={"scope-" + id} size={18} /></span>
      {label}
      <span class="sr-only" id={'audit-mode-' + id + '-hint'}>{hint}</span>
    </label>
  {/each}
</fieldset>
