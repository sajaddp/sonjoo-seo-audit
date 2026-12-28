<script>
  import { formatDate } from '../../../workbench/core.js';
  let { id, date } = $props();
</script>

<span class="audit-stamp">
  <time datetime={date}>{formatDate(date)}</time>
  {#if id}<small dir="ltr" title={id}>#{id.split('-').at(-1)}</small>{/if}
</span>
