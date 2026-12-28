<script>
  import { exportPage } from '../../../workbench/logs.js';
  let { data, filename, next, label } = $props();
</script>

<div class="row">
  <div class="row">
    <button type="button" onclick={() => exportPage(data, filename)}>Export redacted page</button>
    <small class="muted">JSON · {data.rows.length.toLocaleString()} {data.rows.length === 1 ? 'row' : 'rows'} on this page</small>
  </div>
  {#if data.next}<button type="button" onclick={() => next(data.next)}>{label}</button>{/if}
</div>
