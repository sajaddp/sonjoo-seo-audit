<script>
  import { untrack } from 'svelte';
  import { language } from '../../../workbench/locale.js';
  import Icon from '../Icon.svelte';
  let { label, size, expanded = false, detail = true, class: style = '', children } = $props();
  let active = $state(untrack(() => expanded));
  let panel, summary;

  export function reveal() {
    panel.open = true;
    summary.focus({ preventScroll: true });
    summary.scrollIntoView({ block: 'start' });
  }
</script>

<details bind:this={panel} open={expanded} class={['investigation-disclosure', style]} ontoggle={event => { if (event.currentTarget.open) active = true; }}>
  <summary bind:this={summary}>
    <span>{label}</span>{#if Number.isFinite(size)}<span class="investigation-count">{size.toLocaleString(language)}</span>{/if}<Icon name="chevronDown" size={15}/>
  </summary>
  <div class={['investigation-disclosure-body', { 'url-detail-disclosure-body': detail }]}>
    {#if active}{@render children()}{/if}
  </div>
</details>
