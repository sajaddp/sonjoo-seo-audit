<script>
  import { t } from '../../../workbench/locale.js';
  let { visible, all = $bindable(false), count = $bindable(25) } = $props();
</script>

<div class="stack" hidden={!visible}>
  <label class="run-toggle"><input type="checkbox" name="mobileBudget" bind:checked={all} /><strong>{t('All eligible pages')}</strong></label>
  <label class="field profile-field" hidden={all}>
    <span class="label">{t('Mobile attempts')}</span>
    <input id="mobile-budget-count" name="mobileBudget" type="number" min="1" max="4294967295" step="1" required disabled={!visible || all} bind:value={count} />
  </label>
</div>
