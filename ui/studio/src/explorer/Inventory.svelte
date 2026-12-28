<script>
  import { tick, onDestroy } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import Icon from '../Icon.svelte';
  import InventoryTable from './InventoryTable.svelte';
  import InventoryExports from './InventoryExports.svelte';
  import Pagination from './Pagination.svelte';
  import { api } from '../../../workbench/core.js';
  import { isolateLtr, language, t } from '../../../workbench/locale.js';
  import {
    advanced, allowed, clampWidth, columns, discoveryNames, filterTags, groups, maximumWidth,
    minWidth, pageSizes, pageSizeKey, preferenceKey, readPreferences, widthFor,
  } from '../../../workbench/inventory.js';

  let { endpoint, pdfAvailable, onloadstart, onloaded, onsettled, onlayout } = $props();
  const narrow = new MediaQuery('(max-width: 760px)');
  const compactKey = 'sonjoo.inventory.compact.v1';
  const formatter = new Intl.NumberFormat(language);
  const number = n => Number.isFinite(n) ? formatter.format(n) : '—';

  let search, form, filterButton, columnsButton, settings, retryButton, title, rowsArea, pager;
  let filterPanel = $state(false);
  let columnsPanel = $state(false);
  let findColumn = $state('');
  let columnKey = $state('url');
  let layout = $state(readPreferences());
  let viewport = $state(0);
  let compact = $state(false);
  let extraction = $state(false);
  let activeColumns = $derived(columns.filter(({ key }) => layout.visible.includes(key) && (key !== 'customExtraction' || extraction)));
  let sizeColumn = $derived(activeColumns.find(column => column.key === columnKey) ?? columns[0]);
  let selected = $state('');
  let sources = $state.raw([]);
  let draft = $state.raw(new URLSearchParams());
  let searchText = $state('');
  let applied = $state.raw(new URLSearchParams());
  let desired = new URLSearchParams();
  let tags = $derived(filterTags(applied));
  let rows = $state.raw([]);
  let offset = $state(0);
  let limit = $state(pageSizes[0]);
  let total = $state();
  let membership = $state('');
  let notice = $state('');
  let retry = $state.raw(null);
  let request = $state.raw(null);
  let timer;

  try {
    compact = localStorage.getItem(compactKey) === 'true';
    const saved = Number(localStorage.getItem(pageSizeKey));
    if (pageSizes.includes(saved)) limit = saved;
  } catch { /* Preferences still work for this view. */ }

  onDestroy(() => {
    clearTimeout(timer);
    request?.abort();
  });

  function store(key, value) {
    try { localStorage.setItem(key, value); } catch { /* Apply for this page only. */ }
  }

  export function preferences() {
    return $state.snapshot(layout);
  }

  export function current() {
    return { applied, offset, limit, total };
  }

  export function selectUrl(url) {
    selected = url;
    if (!rowsArea) return;
    return [...rowsArea.querySelectorAll('[data-crawl-url]')].find(item => item.dataset.crawlUrl === url);
  }

  function save() {
    store(preferenceKey, JSON.stringify(layout));
    onlayout();
  }

  function changeColumns(key, visible) {
    if (!key) layout = readPreferences({});
    else if (visible) layout.visible.push(key);
    else layout.visible = layout.visible.filter(item => item !== key);
    columnKey = sizeColumn.key;
    save();
    if (!layout.visible.includes(applied.get('sort') ?? 'url')) sortBy('url', 'asc');
  }

  function width(column) {
    return widthFor(column, viewport, narrow.current, layout.widths);
  }

  function resize(column, value) {
    layout.widths[column.key] = clampWidth(value, column);
  }

  function changeWidth(input) {
    if (Number.isFinite(input.valueAsNumber)) {
      resize(sizeColumn, input.valueAsNumber);
      save();
    }
    input.value = width(sizeColumn);
  }

  function focus(item, block = 'nearest') {
    if (!item?.isConnected || item.closest('[hidden]')) return;
    item.focus({ preventScroll: true });
    item.scrollIntoView({ block, inline: 'nearest' });
  }

  export function focusSearch() {
    if (search?.getClientRects().length) {
      focus(search);
      search.select();
    }
  }

  async function toggleColumns() {
    columnsPanel = !columnsPanel;
    await tick();
    focus(columnsPanel ? settings : columnsButton);
  }

  async function toggleFilters() {
    filterPanel = !filterPanel;
    await tick();
    focus(filterPanel ? form.elements.namedItem('indexability') : filterButton);
  }

  function escape(event, toggle) {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    toggle();
  }

  function withSearch(query = desired) {
    const updated = new URLSearchParams(query);
    const value = searchText.trim();
    if (value) updated.set('q', value);
    else updated.delete('q');
    return updated;
  }

  function sortBy(key, direction) {
    const query = withSearch();
    query.set('sort', key);
    query.set('order', direction);
    load(query);
  }

  function navigate(start, row) {
    if (request || !Number.isInteger(start) || start < 0 || start >= total) return;
    const query = withSearch(applied);
    if (query.get('q') !== applied.get('q')) return load(query);
    load(query, start, limit, null, row);
  }

  function changeSize(size) {
    if (!pageSizes.includes(size)) return;
    store(pageSizeKey, String(size));
    load(withSearch(), 0, size);
  }

  function restoreFilters(query) {
    clearTimeout(timer);
    searchText = query.get('q') ?? '';
    draft = new URLSearchParams(query);
  }

  function filters(event) {
    event.preventDefault();
    const query = withSearch();
    for (const [, control] of advanced) query.delete(control.name);
    query.delete('orphans');
    if (event.type === 'reset') restoreFilters(query);
    else for (const [key, value] of new FormData(form)) if (value.trim()) query.set(key, value.trim());
    load(query);
  }

  function remove(key) {
    const query = withSearch();
    query.delete(key);
    if (key.startsWith('extraction')) {
      query.delete('extractionName');
      query.delete('extractionValue');
    }
    restoreFilters(query);
    load(query);
  }

  function scheduleSearch(event) {
    clearTimeout(timer);
    timer = setTimeout(() => load(withSearch()), event.currentTarget.value.trim() ? 220 : 0);
  }

  export function restore(query, start = 0, size = limit, saved, force = false) {
    for (const key of [...query.keys()]) if (!allowed.has(key)) query.delete(key);
    restoreFilters(query);
    if (!force && total != null && !request && applied.toString() === query.toString() && offset === start && limit === size) return false;
    load(query, start, size, saved);
    return true;
  }

  function filterKey(query) {
    const filters = new URLSearchParams(query);
    filters.delete('sort');
    filters.delete('order');
    return filters.toString();
  }

  async function load(query, start = 0, size = limit, saved = null, row = null) {
    if (!rowsArea) await tick();
    if (!rowsArea?.isConnected) return;
    clearTimeout(timer);
    request?.abort();
    const controller = request = new AbortController();
    const previous = document.activeElement;
    desired = new URLSearchParams(query);
    retry = null;
    const filtersChanged = filterKey(query) !== filterKey(applied);
    onloadstart(filtersChanged);
    notice = t('Loading crawl URLs…');
    const params = new URLSearchParams(query);
    params.set('limit', size);
    params.set('offset', start);
    try {
      const data = await api(endpoint + '?' + params, { signal: controller.signal });
      if (request !== controller) return;
      const first = total == null;
      const changed = applied.toString() !== query.toString();
      if (first) sources = data.sources ?? [];
      if (saved) {
        layout = readPreferences(saved);
        columnKey = sizeColumn.key;
      }
      applied = query;
      offset = start;
      total = data.total;
      limit = size;
      rows = Array.isArray(data.rows) ? data.rows : [];
      extraction ||= rows.some(item => item.customExtraction?.length);
      const end = start + rows.length;
      const range = start + 1 === end ? number(end) : isolateLtr(number(start + 1) + '–' + number(end));
      notice = total
        ? t(total === 1 ? 'Showing {range} of {count} URL' : 'Showing {range} of {count} URLs', { range, count: number(total) })
        : t('0 URLs');
      membership = data.population == null || !filterKey(query) ? '' :
        t('{count} of {population} inventory URLs selected, {measured} measured', {
          count: number(total), population: number(data.population), measured: number(data.measured),
        });
      pager.update(total, offset, limit);
      onloaded(data, first, changed, filtersChanged);
      await tick();
      if (request !== controller || ![document.body, previous].includes(document.activeElement)) return;
      if (row != null) focus(rowsArea.querySelectorAll('tbody [data-crawl-url]')[row], 'center');
      else if (previous?.matches('#crawl-previous, #crawl-next')) focus(previous.disabled ? title : previous);
      else if (previous?.classList.contains('investigation-filter-tag') || previous === retryButton) focus(title);
    } catch (error) {
      if (request !== controller) return;
      notice = total == null ? error.message :
        t('Could not update the URL list. Previous results are shown. {error}', { error: error.message });
      retry = () => load(query, start, size, saved, row);
      pager.update(total ?? 0, offset, limit);
      await tick();
      if (request === controller && previous !== search && [document.body, previous].includes(document.activeElement)) focus(retryButton);
    } finally {
      if (request === controller) {
        request = null;
        onsettled();
      }
    }
  }
</script>

<svelte:document onsonjoo:search-pages={focusSearch}/>

<section class="investigation-results" aria-labelledby="crawl-results-title">
  <div class="inventory-controls-bar">
    <form class="inventory-search" role="search" aria-label={t('Search inventory')}
      onsubmit={event => { event.preventDefault(); load(withSearch()); }}>
      <Icon name="search" size={18}/>
      <div class="field investigation-field">
        <label for="crawl-search">{t('Search pages')}</label>
        <input bind:this={search} id="crawl-search" name="q" type="search" maxlength="200" autocomplete="off"
          placeholder={t('URL, title, description, or H1')} bind:value={searchText} oninput={scheduleSearch}/>
      </div>
    </form>
    <div class="inventory-actions">
      <button bind:this={filterButton} type="button" aria-controls="crawl-filter-panel" aria-expanded={filterPanel} onclick={toggleFilters}>
        {t('Filter URLs')} <Icon name="chevronDown" size={15}/>
      </button>
      <button bind:this={columnsButton} type="button" aria-controls="inventory-column-settings" aria-expanded={columnsPanel} onclick={toggleColumns}>
        {t('Columns')} <Icon name="chevronDown" size={15}/>
      </button>
    </div>
  </div>

  <!-- svelte-ignore a11y_no_noninteractive_element_interactions (Escape returns focus to the toggle from any field) -->
  <section id="inventory-column-settings" class="inventory-column-settings" bind:this={settings} tabindex="-1"
    aria-labelledby="inventory-column-title" hidden={!columnsPanel} onkeydown={event => escape(event, toggleColumns)}>
    <label class="row"><input type="checkbox" bind:checked={compact} onchange={event => store(compactKey, String(event.currentTarget.checked))}/> {t('Compact rows')}</label>
    <div class="inventory-column-heading">
      <h4 id="inventory-column-title">{t('Columns')}</h4>
      <button type="button" onclick={() => changeColumns()}>{t('Reset columns')}</button>
    </div>
    <input type="search" placeholder={t('Find a column')} aria-label={t('Find a column')} bind:value={findColumn}/>
    <fieldset class="inventory-column-choices">
      <legend>{t('Visible columns')}</legend>
      {#each columns as { key, label } (key)}
        <label class="inventory-column-choice" hidden={(key === 'customExtraction' && !extraction) || !label.toLowerCase().includes(findColumn.trim().toLowerCase())}>
          <input type="checkbox" disabled={key === 'url'} checked={layout.visible.includes(key)}
            onchange={event => changeColumns(key, event.currentTarget.checked)}/> {label}
        </label>
      {/each}
    </fieldset>
    <div class="inventory-width-controls">
      <div class="field">
        <label for="inventory-size-column">{t('Column to resize')}</label>
        <select id="inventory-size-column" bind:value={columnKey}>
          {#each activeColumns as { key, label } (key)}<option value={key}>{label}</option>{/each}
        </select>
      </div>
      <div class="field">
        <label for="inventory-size-width">{t('Width (px)')}</label>
        <input id="inventory-size-width" type="number" inputmode="numeric" min={minWidth(sizeColumn)} max={maximumWidth} step="1"
          value={width(sizeColumn)} onchange={event => changeWidth(event.currentTarget)}/>
      </div>
    </div>
  </section>

  <div id="crawl-filter-panel" hidden={!filterPanel}>
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (Escape closes the filter group) -->
    <form class="investigation-filter-form" id="crawl-filters" bind:this={form} onsubmit={filters} onreset={filters}
      onkeydown={event => escape(event, toggleFilters)}>
      <div class="inventory-filter-groups">
        {#key draft}
        {#each Object.entries(groups) as [name, fields] (name)}
          <fieldset>
            <legend>{t(name)}</legend>
            {#each fields as [label, control] (control.name)}
              <div class="field investigation-field">
                <label for={control.id}>{t(label)}</label>
                {#if control.choices}
                  <select name={control.name} id={control.id} value={draft.get(control.name) ?? ''}>
                    <option value="">{t(control.first)}</option>
                    {#if control.name === 'source'}
                      {#each sources as source}<option value={source}>{t(discoveryNames[source] ?? source)}</option>{/each}
                    {:else}
                      {#each Object.entries(control.choices) as [value, text]}<option {value}>{t(text)}</option>{/each}
                    {/if}
                  </select>
                {:else}
                  <input {...control} value={draft.get(control.name) ?? ''}/>
                {/if}
              </div>
            {/each}
            {#if name === 'Discovery and links'}
              <label class="investigation-checkbox"><input type="checkbox" name="orphans" value="true" checked={draft.has('orphans')}/> {t('Orphan candidates only')}</label>
            {/if}
          </fieldset>
        {/each}
        {/key}
      </div>
      <div class="investigation-filter-actions">
        <button type="reset">{t('Clear filters')}</button>
        <button type="submit" class="primary">{t('Apply filters')}</button>
      </div>
    </form>
  </div>

  <ul class="investigation-filter-tags" id="crawl-active-filters" aria-label={t('Active filters')} hidden={!tags.length}>
    {#each tags as [key, label] (key)}
      <li><button type="button" class="investigation-filter-tag" aria-label={t('Remove filter: {label}', { label })} onclick={() => remove(key)}>
        {label} <Icon name="close" size={13}/>
      </button></li>
    {/each}
  </ul>
  <div class="investigation-results-head">
    <div class="inventory-range">
      <h3 id="crawl-results-title" tabindex="-1" bind:this={title}>{t('URL inventory')}</h3>
      <p id="crawl-notice" class="investigation-result-status" role="status">{notice}</p>
      <p id="crawl-membership" class="investigation-result-status" hidden={!membership}>{membership}</p>
      <button type="button" id="crawl-retry" bind:this={retryButton} hidden={!retry} onclick={retry}>{t('Retry loading URLs')}</button>
    </div>
    <InventoryExports {endpoint} query={applied} total={total ?? 0} busy={!!request} hidden={!rows.length} {pdfAvailable}/>
  </div>
  <div id="crawl-table-wrap" class="investigation-table" bind:this={rowsArea} aria-busy={request ? 'true' : undefined}>
    {#if total != null}
      <InventoryTable {rows} columns={activeColumns} {selected} {compact} bind:viewport {width} {resize} {save} {sortBy}
        sort={applied.get('sort') ?? 'url'} order={applied.get('order') ?? 'asc'}/>
      {#if !rows.length}
        <p class="inventory-empty investigation-empty">{tags.length ? t('No URLs match this search and filters.') : t('No URLs were recorded for this crawl.')}</p>
      {/if}
    {/if}
  </div>
  <div><Pagination bind:this={pager} sizes={pageSizes} {navigate} resize={changeSize}/></div>
</section>
