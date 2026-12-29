<script lang="ts">
  import { iconPaths } from '../../workbench/core.js';
  let { name, size = 20, class: style = '' }: { name: string; size?: number; class?: string } = $props();
</script>

<svg class={[style, {'directional-icon': ['arrow', 'chevron', 'panel'].includes(name)}]}
  viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor"
  stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
  <path d={iconPaths[name as keyof typeof iconPaths] ?? iconPaths.chevron} />
</svg>
