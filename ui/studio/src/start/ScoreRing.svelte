<script lang="ts">
  let { score, minimum = false }: { score: number | string; minimum?: boolean } = $props();
</script>

<span class={["score-ring", { minimum }]}>
  <svg viewBox="0 0 80 80" aria-hidden="true">
    <circle cx="40" cy="40" r="37" stroke="var(--line)" />
    <circle cx="40" cy="40" r="37" pathLength="100" stroke="currentColor"
      stroke-dasharray={`${Number(score)} 100`} transform="rotate(-90 40 40)" />
  </svg>
  <bdi dir="ltr" class={{precise: String(score).length > 3}}>{score}<span class="sr-only">{" / 100"}</span></bdi>
</span>

<style>
  .score-ring { display: inline-grid; place-items: center; flex: none; width: 5rem; color: var(--ok); }
  .minimum { color: var(--warning); }
  svg, bdi { grid-area: 1 / 1; }
  svg { width: 100%; fill: none; stroke-width: 5; }
  bdi { font-size: 1.65rem; font-weight: 720; line-height: 1; color: var(--ink); }
  .precise { font-size: 1.1rem; }
</style>
