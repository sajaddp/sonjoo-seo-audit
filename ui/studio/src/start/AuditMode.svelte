<script lang="ts">
  import { t } from '../../../workbench/locale.js';
  import { icon } from '../../../workbench/core.js';

  let { modes, selected }: { modes: string[][]; selected: string } = $props();
</script>

<fieldset class="run-modes">
  <legend class="sr-only">{t('Audit mode')}</legend>
  {#each modes as [id, label, hint]}
    <label class="run-mode" title={hint}>
      <input type="radio" name="audit-mode" value={id} aria-label={label} aria-describedby={'audit-mode-' + id + '-hint'} checked={id === selected} />
      <span class="mode-icon" {@attach node => node.replaceChildren(icon('scope-' + id, 18))}></span>
      {label}
      <span class="sr-only" id={'audit-mode-' + id + '-hint'}>{hint}</span>
    </label>
  {/each}
</fieldset>
