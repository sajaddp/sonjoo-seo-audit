<script lang="ts">
  import { language, t } from '../../../workbench/locale.js';

  let { sizes, navigate, resize }: {
    sizes: number[];
    navigate: (offset: number, row?: number) => void;
    resize: (size: number) => void;
  } = $props();
  let total = $state(0);
  let pageSize = $state(1);
  let chosenSize = $state(1);
  let offset = $state(0);
  let page = $state(1);
  let row = $state<number>();
  let pageCount = $derived(Math.ceil(total / pageSize));
  let jumpDialog: HTMLDialogElement;

  export function update(count: number, start: number, size: number) {
    total = count;
    offset = start;
    pageSize = chosenSize = size;
    page = Math.floor(start / size) + 1;
    row = undefined;
    if (jumpDialog.open) jumpDialog.close();
  }

  function jumpToRow(event: SubmitEvent) {
    event.preventDefault();
    if (row === undefined) return;
    jumpDialog.close();
    const start = Math.floor((row - 1) / pageSize) * pageSize;
    navigate(start, row - 1 - start);
  }
</script>

<nav id="crawl-pagination" class="inventory-pager" aria-label={t('Crawl pages')} hidden={!total}>
  <div class="inventory-page-size">
    <label for="crawl-rows-per-page">{t('Rows per page')}</label>
    <select id="crawl-rows-per-page" bind:value={chosenSize} onchange={(e) => resize(Number(e.currentTarget.value))}>
      {#each sizes as size (size)}<option value={size}>{size.toLocaleString(language)}</option>{/each}
    </select>
  </div>
  {#if pageCount > 1}
    <div class="inventory-page-controls">
      <button id="crawl-previous" type="button" disabled={!offset} onclick={() => navigate(offset - pageSize)}>{t('Previous URLs')}</button>
      <form class="inventory-page-jump" onsubmit={(e) => { e.preventDefault(); navigate((page - 1) * pageSize); }}>
        <label for="crawl-page-number">{t('Page')}</label>
        <input id="crawl-page-number" type="number" bind:value={page} min="1" max={pageCount} required
          inputmode="numeric" aria-describedby="crawl-page-count" />
        <span id="crawl-page-count" class="investigation-page-number">{t('of {count}', { count: pageCount.toLocaleString(language) })}</span>
        <button type="submit">{t('Go')}</button>
      </form>
      <button id="crawl-next" type="button" disabled={offset + pageSize >= total} onclick={() => navigate(offset + pageSize)}>{t('Next URLs')}</button>
    </div>
    <button type="button" onclick={() => jumpDialog.showModal()}>{t('Jump to row')}</button>
  {/if}
  <dialog aria-labelledby="row-jump-label" bind:this={jumpDialog} closedby="any">
    <form class="grid gap-3" onsubmit={jumpToRow}>
      <label id="row-jump-label" for="crawl-row-number">{t('Jump to row')}</label>
      <input id="crawl-row-number" type="number" bind:value={row} required min="1" max={total} inputmode="numeric" dir="ltr"
        placeholder={(1).toLocaleString(language) + '–' + total.toLocaleString(language)} />
      <div class="flex justify-end gap-2">
        <button type="button" onclick={() => jumpDialog.close()}>{t('Cancel')}</button>
        <button type="submit" class="primary">{t('Go')}</button>
      </div>
    </form>
  </dialog>
</nav>
