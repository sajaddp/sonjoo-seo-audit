<script>
  import { t } from '../../../workbench/locale.js';
  import { urlDetailHref } from '../../../workbench/core.js';
  import { quantity, address, describeNode, linkedFixes } from './model.js';

  let { data, context, node, nodes, branchUrls, focusedUrl, observedDistances, hash, crawl, start, changeRoot, explore, selectUrl } = $props();
  let heading = $state();
  const path = $derived.by(() => {
    const chain = [];
    if (crawl) for (let at = node; at; at = nodes.get(at.pathParent)) chain.unshift(at);
    return chain;
  });

  export function focus() {
    heading.focus({ preventScroll: true });
    heading.scrollIntoView({ block: 'nearest' });
  }

  function connections(incoming) {
    const own = incoming ? 'targetUrl' : 'sourceUrl';
    const other = incoming ? 'sourceUrl' : 'targetUrl';
    const pairs = data.edges.filter(edge => edge[own] === node.url && nodes.has(edge[other]) && (!branchUrls || branchUrls.includes(edge[other])));
    const total = data.focused?.url === node.url ? data.focused[incoming ? 'incoming' : 'outgoing'] : null;
    const entries = pairs.slice(0, 8).map(edge => {
      const neighbor = nodes.get(edge[other]);
      const kinds = [
        edge.followed ? t('{count} followed', { count: quantity(edge.followed) }) : '',
        edge.nofollow ? quantity(edge.nofollow) + ' nofollow' : '',
        Number.isInteger(edge.brokenLinkStatus) ? t('Recorded link check HTTP ') + edge.brokenLinkStatus : '',
      ].filter(Boolean).join(' · ');
      return { neighbor, kinds };
    });
    const description = !data.coverage.graphAvailable ? t('Link evidence is unavailable.')
      : Number.isFinite(total) ? t('{shown} of {total} recorded connections shown', { shown: quantity(entries.length), total: quantity(total) })
        : entries.length ? t('Recorded connections to URLs in this view') : t('No connections to other URLs in this view');
    return { entries, description };
  }
</script>

<section class="panel architecture-inspector" aria-label={t('URL and links')}>
  <h3 tabindex="-1" bind:this={heading}>{t('URL and links')}</h3>
  {#if !node}
    <p>{t('Select a URL to see its recorded relationships.')}</p>
  {:else}
    {const { facts, notes } = $derived(describeNode(data, node, observedDistances))}
    <p class="architecture-inspector-url" dir="ltr" title={address(node)}>{address(node)}</p>
    {#if node.queryRedacted}<p class="muted">{t('Query withheld')}</p>{/if}
    {#if node.title}<p class="architecture-inspector-title" dir="auto">{node.title}</p>{/if}
    <div class="architecture-actions">
      <a href={urlDetailHref(node.url, hash)}>{t('Open URL details')}</a>
      <button type="button" disabled={!data.coverage.graphAvailable || focusedUrl === node.url} onclick={() => explore(node.url)}>{t('Explore this URL’s links')}</button>
    </div>
    {#if crawl}
      <section class="discovery-path">
        <h4>{t(start ? 'Exploratory path' : 'First discovery')}</h4>
        <ol>
          {#each path as at}
            <li><a dir="ltr" href={urlDetailHref(at.url, hash)}>{address(at)}</a> · {at.pathSource}</li>
          {/each}
        </ol>
        <div class="architecture-actions">
          <button type="button" disabled={start === node.url || !data.coverage.graphAvailable} onclick={() => changeRoot(node.url)}>{t('Start here')}</button>
          {#if start}<button type="button" onclick={() => changeRoot()}>{t('Reset to recorded tree')}</button>{/if}
        </div>
      </section>
    {/if}
    <dl class="architecture-facts">
      {#each facts as [key, value, title]}
        <div><dt>{key}</dt><dd>{#if title}<span {title}>{value}</span>{:else}{value}{/if}</dd></div>
      {/each}
    </dl>
    {#each notes as note}<p class="architecture-note">{note}</p>{/each}
    <div class="architecture-relationships">
      {#each [true, false] as incoming}
        {const { entries, description } = $derived(connections(incoming))}
        <div class="architecture-relationship">
          <h4>{t(incoming ? 'Links to this URL' : 'Links from this URL')}</h4>
          <p class="muted">{description}</p>
          {#if entries.length}
            <ul>
              {#each entries as { neighbor, kinds }}
                <li>
                  <button type="button" dir="ltr" onclick={() => selectUrl(neighbor.url, true)}>{address(neighbor)}</button>
                  {#if kinds}<span class="muted">{kinds}</span>{/if}
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      {/each}
    </div>
    <div class="architecture-actions">
      {#each linkedFixes(context, node) as { rule, label }}<a href={'#fix-' + rule}>{label}</a>{/each}
    </div>
  {/if}
</section>
