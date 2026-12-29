<script>
  import Icon from '../Icon.svelte';
  import { t } from '../../../workbench/locale.js';
  import UrlStatus from './UrlStatus.svelte';
  import { urlDetailHref } from '../../../workbench/core.js';
  import { extractionPreview, minWidth, maximumWidth, previewValue, urlOrigin } from '../../../workbench/inventory.js';

  let { rows, columns, sort, order, selected, compact, viewport = $bindable(), width, resize, save, sortBy } = $props();
  let totalWidth = $derived(columns.reduce((sum, column) => sum + width(column), 0));
  let pinned = $derived(viewport >= 660 && totalWidth > viewport && width(columns[0]) < viewport / 2);
  let dragged = $state.raw(null);

  function direction(handle) {
    return getComputedStyle(handle).direction === 'rtl' ? -1 : 1;
  }

  function adjust(event, column) {
    const step = (event.shiftKey ? 36 : 12) * direction(event.currentTarget);
    const current = width(column);
    const value = { ArrowLeft: current - step, ArrowRight: current + step, Home: minWidth(column), End: maximumWidth }[event.key];
    if (!Number.isFinite(value)) return;
    event.preventDefault();
    resize(column, value);
    save();
  }

  function startDrag(event, column) {
    if (event.button !== 0 || !event.isPrimary) return;
    const handle = event.currentTarget;
    dragged = { key: column.key, id: event.pointerId, start: event.clientX, width: width(column), sign: direction(handle) };
    handle.setPointerCapture(event.pointerId);
  }

  function drag(event, column) {
    if (dragged?.key !== column.key || dragged.id !== event.pointerId) return;
    resize(column, dragged.width + (event.clientX - dragged.start) * dragged.sign);
  }

  function endDrag(event) {
    if (dragged?.id !== event.pointerId) return;
    dragged = null;
    save();
  }
</script>

{#snippet preview(value, address = false)}
  {#if value == null}
    <span class="inventory-no-reading"><span aria-hidden="true">—</span><span class="sr-only">{t('Not measured')}</span></span>
  {:else if value === ''}
    <span class="inventory-no-reading">{t('Missing')}</span>
  {:else}
    <span class={['inventory-preview', { 'investigation-address': address }]} title={value}>{value}</span>
  {/if}
{/snippet}

{#snippet cell(row, column)}
  {const key = $derived(column.key)}
  {#if key === 'url'}
    {const origin = $derived(urlOrigin(row.url))}
    <a class="investigation-url-link investigation-address" href={urlDetailHref(row.url)} data-crawl-url={row.url}
      aria-current={row.url === selected ? 'location' : undefined} title={row.url} aria-label={row.url}>
      {#if origin}<span><span class="inventory-origin">{origin}</span>{row.url.slice(origin.length)}</span>{:else}{row.url}{/if}
    </a>
  {:else if key === 'status'}
    <UrlStatus {row} index={false} narrow={width(column) < column.width}/>
  {:else if key === 'indexability'}
    <div>
      <UrlStatus {row} http={false}/>
      {#if row.orphanCandidate === null}<small>{t('Incomplete link coverage')}</small>
      {:else if row.orphanCandidate}<small class="investigation-orphan">{t('Orphan candidate')}</small>{/if}
    </div>
  {:else if key === 'customExtraction'}
    {const entries = $derived(row.customExtraction)}
    {#if Array.isArray(entries) && entries.length}
      <div class="inventory-extraction">
        {#each entries.slice(0, 3) as entry}
          {@render preview(extractionPreview(entry))}
        {/each}
        {#if entries.length > 3}<small class="muted">{t('{count} more in URL details', { count: entries.length - 3 })}</small>{/if}
      </div>
    {:else}
      {@render preview(null)}
    {/if}
  {:else}
    {const value = $derived(previewValue(row, column))}
    {#if column.unit && value != null}{value}{:else}{@render preview(value, column.address)}{/if}
  {/if}
{/snippet}

<div class="inventory-table-area">
  <p class="inventory-scroll-hint" aria-hidden="true" hidden={!viewport || totalWidth <= viewport}>
    {t('Scroll for more columns')} <Icon name="arrow" size={13}/>
  </p>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard users need the horizontally scrollable region) -->
  <div class="table-scroll inventory-scroll" role="region" aria-label={t('Crawl URL inventory')} tabindex="0"
    bind:clientWidth={viewport} style:scroll-padding-inline-start={pinned ? width(columns[0]) + 'px' : undefined}>
    <table id="crawl-table" class={['inventory-table', { dense: compact, 'pin-url': pinned }]} style:width={totalWidth + 'px'}>
      <colgroup>
        {#each columns as column (column.key)}<col style:width={width(column) + 'px'} />{/each}
      </colgroup>
      <thead><tr>
        {#each columns as column (column.key)}
          {const descending = $derived(sort === column.key && order === 'desc')}
          <th scope="col" aria-label={column.label} data-column={column.key}
            aria-sort={sort === column.key ? descending ? 'descending' : 'ascending' : undefined}>
            <button type="button" class="inventory-sort" onclick={() => sortBy(column.key, sort === column.key && order === 'asc' ? 'desc' : 'asc')}
              aria-label={column.key === 'customExtraction' ? t('Sort by matched extraction rules') : t('Sort by {column}', { column: column.label })}>
              <span>{column.label}</span><Icon name="chevronDown" size={12} class={descending ? 'is-descending' : ''}/>
            </button>
            <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (ARIA adjustable separator) -->
            <span class="inventory-resize" role="separator" tabindex="0" aria-label={t('Resize {column}', { column: column.label })}
              aria-orientation="vertical" aria-controls="crawl-table" aria-valuemin={minWidth(column)} aria-valuemax={maximumWidth}
              aria-valuenow={width(column)} aria-valuetext={t('{width} pixels', { width: width(column) })}
              data-dragging={dragged?.key === column.key ? 'true' : undefined}
              onkeydown={event => adjust(event, column)} onpointerdown={event => startDrag(event, column)}
              onpointermove={event => drag(event, column)} onlostpointercapture={endDrag}></span>
          </th>
        {/each}
      </tr></thead>
      <tbody>
        {#each rows as row (row.url)}
          <tr>
            {#each columns as column (column.key)}
              <td data-column={column.key} class={{ 'inventory-number': column.unit }}>{@render cell(row, column)}</td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</div>
