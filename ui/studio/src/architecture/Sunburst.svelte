<script>
  import { language, t } from '../../../workbench/locale.js';
  import { crawlBranches, directoryWindow } from '../../../workbench/architecture-graph.js';
  import { quantity } from './model.js';
  import { branchBand } from './colors.js';
  let { color, nodes, matches, selectBranch, crawl } = $props();
  const colors = ['#136e75', '#6359aa', '#b25c26', '#3067ad', '#947228', '#387644'];
  const byUrl = $derived(new Map(nodes.map(node => [node.url, node])));
  const mark = part => branchBand(color, part, byUrl);
  const root = $derived(crawl ? crawlBranches(nodes) : directoryWindow(nodes));
  let current = $state.raw(null), heading;
  const scope = $derived(current ?? root);
  const count = $derived(scope.urls.length);
  const crumbs = $derived.by(() => {
    const parts = [];
    for (let part = scope; part; part = part.parent) parts.unshift(part);
    return parts;
  });
  const paths = $derived.by(rings);

  function show(part) {
    current = part;
    selectBranch(part.urls, false);
    heading.focus();
  }

  const point = (angle, radius) => [Math.sin(angle) * radius, -Math.cos(angle) * radius].join(' ');
  const percent = new Intl.NumberFormat(language, { style: 'percent', minimumFractionDigits: 1, maximumFractionDigits: 1 });
  const share = part => quantity(part.urls.length) + ' · ' + percent.format(part.urls.length / count);
  const describe = part => part.label + ' · ' + share(part) + (mark(part) ? ' · ' + mark(part)[0] : '');

  function rings() {
    const paths = [];
    function draw(part, start, depth, parentColor) {
      let angle = start;
      let index = 0;
      for (const child of part.children.values()) {
        const span = 2 * Math.PI * child.urls.length / count;
        const end = angle + Math.min(span, 2 * Math.PI - .00001);
        const outer = 90 + depth * 36;
        const inner = outer - 35;
        const arc = radius => `A ${radius} ${radius} 0 ${Number(span > Math.PI)}`;
        const fill = mark(child)?.[1] ?? parentColor ?? colors[index++ % colors.length];
        const d = `M ${point(angle, inner)} L ${point(angle, outer)} ${arc(outer)} 1 ${point(end, outer)}
          L ${point(end, inner)} ${arc(inner)} 0 ${point(angle, inner)} Z`;
        paths.push({ d, fill, depth, child });
        if (depth < 3) draw(child, angle, depth + 1, fill);
        angle += span;
      }
    }
    draw(scope, 0, 0);
    return paths;
  }
</script>

<nav class="architecture-actions" aria-label={t('Sunburst path')}>
  <button type="button" onclick={() => show(root)}>{t('Reset')}</button>
  {#each crumbs as part}
    {#if part === scope}<strong aria-current="location" dir="auto">{part.label}</strong>
    {:else}<button type="button" onclick={() => show(part)}><bdi>{part.label}</bdi></button>{/if}
  {/each}
</nav>
<h3 bind:this={heading} tabindex="-1" class="sr-only">{crumbs.map(c => c.label).join(' / ')}</h3>
<p class="architecture-note">
  {t('{count} URLs in scope. Showing {shown} of {total} filtered URLs. Angles show the share of this scope. Up to four rings at once.', { count: quantity(count), shown: quantity(root.urls.length), total: quantity(matches) })}
  {t(crawl ? 'Each ring adds one discovery step. This URL counts the parent itself. Select a branch for deeper steps.' : 'Paths deeper than six folders are grouped at level six.')}
</p>
<div class="sunburst-layout">
  <svg viewBox="-205 -205 410 410" aria-hidden="true">
    {#each paths as {d, fill, depth, child}}
      <path {d} {fill} fill-opacity={color === 'status' ? 1 - depth * .13 : 1} stroke="#fff" stroke-width="1" aria-hidden="true"
        onclick={() => show(child)}><title>{describe(child)}</title></path>
    {:else}
      <circle r="82" stroke={mark(scope)?.[1] ?? colors[0]} stroke-width="35" fill="none"><title>{describe(scope)}</title></circle>
    {/each}
    <text text-anchor="middle" y="6" fill="currentColor">{quantity(count)}{count === 1 ? ' URL' : t(' URLs')}</text>
  </svg>
  <div class="sunburst-list" role="group" aria-label={t(crawl ? 'Discovery branches' : 'Directory sizes')}>
    {#each paths.filter(p => !p.depth) as {child, fill}}
      <button type="button" data-folder={child.label} style:--swatch={fill} onclick={() => show(child)}>
        <bdi>{child.label}</bdi> · <bdi dir="ltr">{share(child)}</bdi>{#if mark(child)} · {mark(child)[0]}{/if}
      </button>
    {:else}<p>{t('Matching URLs are listed in the table.')} {mark(scope)?.[0] ?? ''}</p>{/each}
  </div>
</div>
<button type="button" onclick={() => selectBranch(scope.urls, true)}>{t("Browse matching URLs")}</button>
