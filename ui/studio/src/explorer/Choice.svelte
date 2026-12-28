<script>
  import { t } from '../../../workbench/locale.js';

  let { id, label, options, value = $bindable(), onchange } = $props();
</script>

<div class="field investigation-field">
  <label for={id}>{t(label)}</label>
  <select {id} bind:value {onchange}>
    {#each Object.entries(options) as [key, name]}<option value={key}>{t(name)}</option>{/each}
  </select>
</div>
