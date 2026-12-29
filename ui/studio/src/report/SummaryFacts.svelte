<script>
  let { items } = $props();
</script>

<dl class="report-small-facts">
  {#each items as [label, value, link]}
    {#if value != null && value !== ''}
      <div>
        <dt>{label}</dt>
        <dd>
          {#if link}<a href={link.href} aria-label={link.label}>{value}</a>
          {:else}{value}{/if}
        </dd>
      </div>
    {/if}
  {/each}
</dl>
