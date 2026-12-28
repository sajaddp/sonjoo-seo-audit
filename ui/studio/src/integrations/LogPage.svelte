<script>
  import { counted } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { exportPage } from '../../../workbench/logs.js';
  let { data, filename, next, label } = $props();
</script>

<div class="row">
  <div class="row">
    <button type="button" onclick={() => exportPage(data, filename)}>{t('Export redacted page')}</button>
    <small class="muted">JSON · {counted(data.rows.length, 'row')} {t('on this page')}</small>
  </div>
  {#if data.next}<button type="button" onclick={() => next(data.next)}>{label}</button>{/if}
</div>
