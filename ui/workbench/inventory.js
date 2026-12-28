import { t } from './locale.js';
import { el, icon } from './core.js';
import { extractionStatus } from './extraction-results.js';

const preferenceKey = 'sonjoo-inventory-columns-v1';
const maximumWidth = 720;
const resizeStep = 12;
const narrowView = '(max-width: 760px)';
const integers = new Intl.NumberFormat();
const decimals = new Intl.NumberFormat(undefined, { maximumFractionDigits: 3 });

const columns = [
  { key: 'url', label: 'URL', width: 420, min: 120, essential: true },
  { key: 'status', label: 'HTTP', width: 112, min: 64, mobile: 66, essential: true },
  { key: 'indexability', label: t('Indexability'), width: 156, min: 94, mobile: 100, essential: true },
  { key: 'title', label: t('Page title'), width: 380, min: 140, essential: true },
  { key: 'metaDescription', label: t('Meta description'), width: 320 },
  { key: 'h1', label: 'First H1', width: 280 },
  { key: 'h1Count', label: 'H1 count', width: 112, unit: 'count' },
  { key: 'wordCount', label: 'Word count', width: 130, unit: 'count' },
  { key: 'canonical', label: 'Canonical URL', width: 280, address: true },
  { key: 'canonicalState', label: 'Canonical state', width: 156 },
  { key: 'robotsDirectives', label: 'Robots directives', width: 185 },
  { key: 'finalUrl', label: 'Final URL', width: 280, address: true },
  { key: 'finalStatus', label: 'Final HTTP', width: 115, unit: 'count' },
  { key: 'redirectCount', label: t('Redirects'), width: 116, unit: 'count' },
  { key: 'contentType', label: 'Content type', width: 174 },
  { key: 'responseTimeMs', label: t('Response time'), width: 140, unit: 'ms' },
  { key: 'sources', label: 'Discovery source', width: 190 },
  { key: 'measurement', label: 'Discovery measurement', width: 215 },
  { key: 'depth', label: 'Crawl scheduling depth', width: 162, unit: 'count' },
  { key: 'inlinkCount', label: 'Inlinks', width: 100, unit: 'count' },
  { key: 'internalOutlinkCount', label: 'Internal outlinks', width: 148, unit: 'count' },
  { key: 'externalOutlinkCount', label: 'External outlinks', width: 148, unit: 'count' },
  { key: 'rendered', label: 'Rendered HTML', width: 152 },
  { key: 'lcpMs', label: 'LCP', width: 105, unit: 'ms' },
  { key: 'cls', label: 'CLS', width: 93, unit: 'decimal' },
  { key: 'inpMs', label: 'INP', width: 105, unit: 'ms' },
  { key: 'customExtraction', label: t('Custom extraction'), width: 330 },
];

export const inventoryKeys = columns.map(c=>c.key);

const defaultKeys = columns.filter((column) => column.essential).map((column) => column.key);
const defaultTotalWidth = columns.reduce((width, column) => width + (column.essential ? column.width : 0), 0);
const minWidth = (column) => column.min ?? 84;
const clampWidth = (value, column) => Math.round(Math.max(minWidth(column), Math.min(maximumWidth, value)));

function readPreferences(snapshot) {
  const defaults = { visible: new Set(defaultKeys), widths: {} };
  try {
    const saved = snapshot ?? JSON.parse(localStorage.getItem(preferenceKey));
    if (!Array.isArray(saved?.visible)) return defaults;
    return {
      visible: new Set(columns.filter(({ key }) => key === 'url' || saved.visible.includes(key)).map(({ key }) => key)),
      widths: Object.fromEntries(columns.flatMap((column) => {
        const width = saved.widths?.[column.key];
        return Number.isFinite(width) ? [[column.key, clampWidth(width, column)]] : [];
      })),
    };
  } catch {
    return defaults;
  }
}

function notMeasured() {
  return el('span', { class: 'inventory-no-reading' },
    el('span', { 'aria-hidden': 'true' }, '—'), el('span', { class: 'sr-only' }, t('Not measured')));
}

function preview(value, { address = false } = {}) {
  if (value == null) return notMeasured();
  if (value === '') return el('span', { class: 'inventory-no-reading' }, t('Missing'));
  return el('span', { class: `inventory-preview${address ? ' investigation-address' : ''}`, title: value }, value);
}

function extractionPreview(entries) {
  if (!Array.isArray(entries) || !entries.length) return notMeasured();
  return el('div', { class: 'inventory-extraction' }, entries.slice(0, 3).map((entry) => {
    const outcome = extractionStatus(entry.status);
    const matches = entry.matches > 1 ? ` (${integers.format(entry.matches)} matches)` : '';
    const limited = entry.truncated ? ' · Limited' : '';
    const recorded = entry.preview === '' ? '(empty value)' : entry.preview ?? outcome;
    return preview(`${entry.name}: ${recorded}${matches}${limited}`);
  }), entries.length > 3 && el('small', { class: 'muted' }, `${integers.format(entries.length - 3)} more in URL details`));
}

export function createInventoryTable({ renderUrl, renderStatus, renderIndexability, sourceLabel, measurementLabel, onSort }) {
  let { visible, widths } = readPreferences();
  let rows = [];
  let sort = 'url';
  let direction = 'asc';
  let activeColumns = [];
  let headerElements = new Map();
  let viewportWidth = 0;
  let viewportIsNarrow;
  let observingViewport = false;
  let extractionAvailable = false;
  let extractionChoice;
  let dragged;

  const group = el('colgroup');
  const headers = el('tr');
  const body = el('tbody');
  const table = el('table', { id: 'crawl-table', class: 'inventory-table' }, group, el('thead', {}, headers), body);
  const wrap = el('div', { class: 'table-scroll inventory-scroll', role: 'region', 'aria-label': t('Crawl URL inventory'), tabindex: 0 }, table);
  const scrollHint = el('p', { class: 'inventory-scroll-hint', 'aria-hidden': 'true', hidden: true }, t('Scroll for more columns'), icon('arrow', 13));
  const tableArea = el('div', { class: 'inventory-table-area' }, scrollHint, wrap);
  const sizeColumn = el('select', { id: 'inventory-size-column' });
  const widthInput = el('input', { id: 'inventory-size-width', type: 'number', inputmode: 'numeric', max: maximumWidth, step: 1 });
  const settings = el('section', { id: 'inventory-column-settings', class: 'inventory-column-settings', 'aria-labelledby': 'inventory-column-title', hidden: true });
  const controls = el('button', { type: 'button', 'aria-controls': settings.id, 'aria-expanded': false },
    t('Columns'), icon('chevronDown', 15));
  const reset = el('button', { type: 'button' }, t('Reset columns'));
  const compact = el('input', { type: 'checkbox', onChange: () => {
    table.classList.toggle('dense', compact.checked);
    try { localStorage.setItem('sonjoo.inventory.compact.v1', String(compact.checked)); } catch { /* Per-view only. */ }
  } });
  try { compact.checked = localStorage.getItem('sonjoo.inventory.compact.v1') === 'true'; } catch { /* Use regular rows. */ }
  table.classList.toggle('dense', compact.checked);
  const narrow = matchMedia(narrowView);
  const checkboxes = new Map();

  function save() {
    try {
      localStorage.setItem(preferenceKey, JSON.stringify({ visible: [...visible], widths }));
    } catch {
      // Preferences still apply for the current view when browser storage is unavailable.
    }
  }

  function defaultWidth(column) {
    if (!narrow.matches) {
      // Keep short headers legible on a narrow inventory.
      if (viewportWidth && viewportWidth < 860 && column.mobile) return column.width;
      return column.essential && viewportWidth
        ? clampWidth(Math.floor(column.width * viewportWidth / defaultTotalWidth), column)
        : column.width;
    }
    if (column.key === 'url') return Math.max(122, Math.min(290, viewportWidth ? viewportWidth - 166 : window.innerWidth - 200));
    return column.mobile ?? column.width;
  }

  function widthFor(column) {
    return widths[column.key] ?? defaultWidth(column);
  }

  function updateTableWidth() {
    const width = activeColumns.reduce((sum, column) => sum + widthFor(column), 0);
    table.style.width = `${width}px`;
    const urlWidth = widthFor(columns[0]);
    const pinned = viewportWidth >= 660 && width > viewportWidth && urlWidth < viewportWidth / 2;
    table.classList.toggle('pin-url', pinned);
    wrap.style.scrollPaddingInlineStart = pinned ? `${urlWidth}px` : '';
    scrollHint.hidden = !viewportWidth || width <= viewportWidth;
  }

  function syncWidthField() {
    const column = activeColumns.find(({ key }) => key === sizeColumn.value);
    if (!column) return;
    widthInput.min = minWidth(column);
    widthInput.value = widthFor(column);
  }

  function setWidth(column, width) {
    widths[column.key] = clampWidth(width, column);
    const parts = headerElements.get(column.key);
    parts.col.style.width = `${widths[column.key]}px`;
    parts.handle.setAttribute('aria-valuenow', widths[column.key]);
    parts.handle.setAttribute('aria-valuetext', `${widths[column.key]} pixels`);
    if (sizeColumn.value === column.key) syncWidthField();
    updateTableWidth();
  }

  function resizeHandle(column) {
    const handle = el('span', {
      class: 'inventory-resize', role: 'separator', tabindex: 0,
      'aria-label': t('Resize {column}', { column: column.label }), 'aria-orientation': 'vertical', 'aria-controls': table.id,
      'aria-valuemin': minWidth(column), 'aria-valuemax': maximumWidth,
      'aria-valuenow': widthFor(column), 'aria-valuetext': `${widthFor(column)} pixels`,
    });
    const sign = () => getComputedStyle(table).direction === 'rtl' ? -1 : 1;
    handle.addEventListener('keydown', (event) => {
      const step = event.shiftKey ? resizeStep * 3 : resizeStep;
      let width;
      if (event.key === 'ArrowLeft') width = widthFor(column) - step * sign();
      if (event.key === 'ArrowRight') width = widthFor(column) + step * sign();
      if (event.key === 'Home') width = minWidth(column);
      if (event.key === 'End') width = maximumWidth;
      if (width == null) return;
      event.preventDefault();
      setWidth(column, width);
      save();
    });
    handle.addEventListener('pointerdown', (event) => {
      if (event.button !== 0 || !event.isPrimary) return;
      dragged = { handle, id: event.pointerId, start: event.clientX, width: widthFor(column), sign: sign() };
      handle.setPointerCapture(event.pointerId);
      handle.dataset.dragging = 'true';
    });
    handle.addEventListener('pointermove', (event) => {
      if (dragged?.handle !== handle || dragged.id !== event.pointerId) return;
      setWidth(column, dragged.width + (event.clientX - dragged.start) * dragged.sign);
    });
    handle.addEventListener('lostpointercapture', (event) => {
      if (dragged?.handle !== handle || dragged.id !== event.pointerId) return;
      delete handle.dataset.dragging;
      dragged = undefined;
      save();
    });
    return handle;
  }

  function syncSort() {
    for (const [key, { header, arrow }] of headerElements) {
      const sorted = key === sort;
      if (sorted) header.setAttribute('aria-sort', direction === 'desc' ? 'descending' : 'ascending');
      else header.removeAttribute('aria-sort');
      arrow.classList.toggle('is-descending', sorted && direction === 'desc');
    }
  }

  function buildHeaders() {
    const selected = sizeColumn.value;
    activeColumns = columns.filter(({ key }) => visible.has(key) && (key !== 'customExtraction' || extractionAvailable));
    headerElements = new Map();
    group.replaceChildren(...activeColumns.map((column) => {
      const col = el('col');
      const header = el('th', { scope: 'col', 'aria-label': column.label, dataset: { column: column.key } });
      const arrow = icon('chevronDown', 12);
      const sortLabel = column.key === 'customExtraction' ? 'Sort by matched extraction rules' : t('Sort by {column}', { column: column.label });
      const target = el('button', { type: 'button', class: 'inventory-sort', 'aria-label': sortLabel,
        onclick: () => onSort(column.key, sort === column.key && direction === 'asc' ? 'desc' : 'asc') },
      el('span', {}, column.label), arrow);
      const handle = resizeHandle(column);
      col.style.width = `${widthFor(column)}px`;
      header.append(target, handle);
      headerElements.set(column.key, { header, arrow, handle, col });
      return col;
    }));
    headers.replaceChildren(...[...headerElements.values()].map(({ header }) => header));
    sizeColumn.replaceChildren(...activeColumns.map(({ key, label }) => el('option', { value: key }, label)));
    if (visible.has(selected)) sizeColumn.value = selected;
    syncWidthField();
    updateTableWidth();
    syncSort();
  }

  function cell(row, column) {
    const { key, unit, address } = column;
    const value = row[key];
    if (key === 'url') {
      const link = renderUrl(value);
      link.title = value;
      try {
        const url = new URL(value);
        if (value.startsWith(url.origin + '/')) {
          link.setAttribute('aria-label', value);
          link.replaceChildren(el('span', {}, el('span', { class: 'inventory-origin' }, url.origin), value.slice(url.origin.length)));
        }
      } catch {
        // Keep the recorded text for addresses the browser cannot parse.
      }
      return link;
    }
    if (key === 'status') return renderStatus(row);
    if (key === 'indexability') return el('div', {}, renderIndexability(row),
      row.orphanCandidate === null && el('small', {}, t('Incomplete link coverage')),
      row.orphanCandidate && el('small', { class: 'investigation-orphan' }, t('Orphan candidate')));
    if (key === 'sources') return preview(sourceLabel(row) || null);
    if (key === 'measurement') return preview(measurementLabel?.(value) || value);
    if (key === 'canonical') return preview(row.canonicalState === 'missing' ? '' : value, { address });
    if (key === 'canonicalState') return preview(({ self: 'Self-referencing', other: 'Different URL', missing: '' })[value] ?? null);
    if (key === 'robotsDirectives') return preview(Array.isArray(value) ? value.join(', ') || 'None' : null);
    if (key === 'rendered') return preview(typeof value === 'boolean' ? value ? 'Available' : t('Unavailable') : null);
    if (key === 'customExtraction') return extractionPreview(value);
    if (unit) {
      if (!Number.isFinite(value)) return notMeasured();
      if (unit === 'ms') return `${integers.format(value)} ms`;
      return (unit === 'decimal' ? decimals : integers).format(value);
    }
    return preview(value, { address });
  }

  function renderBody() {
    body.replaceChildren(...rows.map((row) => el('tr', {}, activeColumns.map((column) =>
      el('td', { dataset: { column: column.key }, class: column.unit ? 'inventory-number' : null }, cell(row, column))))));
  }

  function setSettings(open) {
    const focusInside = settings.contains(document.activeElement);
    settings.hidden = !open;
    controls.setAttribute('aria-expanded', open);
    if (open) settings.focus();
    else if (focusInside) controls.focus();
  }

  controls.addEventListener('click', () => setSettings(settings.hidden));
  settings.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    setSettings(false);
  });

  const choices = columns.map(({ key, label }) => {
    const choice = el('input', { type: 'checkbox', checked: visible.has(key), disabled: key === 'url' });
    checkboxes.set(key, choice);
    choice.addEventListener('change', () => {
      if (choice.checked) visible.add(key);
      else visible.delete(key);
      buildHeaders();
      renderBody();
      save();
      if (!visible.has(sort)) onSort('url', 'asc');
    });
    const option = el('label', { class: 'inventory-column-choice' }, choice, label);
    if (key === 'customExtraction') {
      extractionChoice = option;
      option.hidden = true;
    }
    return option;
  });
  sizeColumn.addEventListener('change', syncWidthField);
  widthInput.addEventListener('change', () => {
    const column = activeColumns.find(({ key }) => key === sizeColumn.value);
    if (!column) return;
    if (widthInput.value === '' || !Number.isFinite(widthInput.valueAsNumber)) {
      syncWidthField();
      return;
    }
    setWidth(column, widthInput.valueAsNumber);
    save();
  });
  reset.addEventListener('click', () => {
    visible = new Set(defaultKeys);
    widths = {};
    for (const [key, choice] of checkboxes) choice.checked = visible.has(key);
    buildHeaders();
    renderBody();
    save();
    if (!visible.has(sort)) onSort('url', 'asc');
  });
  settings.tabIndex = -1;
  const find = el('input', { type: 'search', placeholder: t('Find a column'), 'aria-label': t('Find a column'),
    oninput: () => {
      for (const option of choices) {
        option.hidden = (option === extractionChoice && !extractionAvailable)
          || !option.textContent.toLowerCase().includes(find.value.trim().toLowerCase());
      }
    } });
  settings.append(
    el('label', { class: 'row' }, compact, t('Compact rows')),
    el('div', { class: 'inventory-column-heading' }, el('h4', { id: 'inventory-column-title' }, t('Columns')), reset), find,
    el('fieldset', { class: 'inventory-column-choices' }, el('legend', {}, t('Visible columns')), choices),
    el('div', { class: 'inventory-width-controls' },
      el('div', { class: 'field' }, el('label', { for: sizeColumn.id }, t('Column to resize')), sizeColumn),
      el('div', { class: 'field' }, el('label', { for: widthInput.id }, t('Width (px)')), widthInput)),
  );
  buildHeaders();

  // On narrow screens the first three default columns fit while the table remains scrollable.
  const viewportChanged = ([entry]) => {
    if (!wrap.isConnected) {
      viewportObserver.disconnect();
      observingViewport = false;
      viewportWidth = 0;
      return;
    }
    const width = Math.floor(entry.contentRect.width);
    if (!width || (width === viewportWidth && narrow.matches === viewportIsNarrow)) return;
    viewportWidth = width;
    viewportIsNarrow = narrow.matches;
    for (const column of activeColumns) {
      if (widths[column.key] != null) continue;
      const { col, handle } = headerElements.get(column.key);
      const width = defaultWidth(column);
      col.style.width = `${width}px`;
      handle.setAttribute('aria-valuenow', width);
      handle.setAttribute('aria-valuetext', `${width} pixels`);
    }
    syncWidthField();
    updateTableWidth();
  };
  const viewportObserver = new ResizeObserver(viewportChanged);

  return {
    controls, settings,
    preferences: () => ({ visible: [...visible], widths }),
    restore(snapshot) {
      ({ visible, widths } = readPreferences(snapshot));
      for (const [key, choice] of checkboxes) choice.checked = visible.has(key);
      buildHeaders();
      renderBody();
    },
    render(nextRows, { sort: nextSort = 'url', direction: nextDirection = 'asc' } = {}) {
      if (!observingViewport) {
        viewportObserver.observe(wrap);
        observingViewport = true;
      }
      rows = nextRows;
      sort = nextSort;
      direction = nextDirection;
      if (!extractionAvailable && rows.some((row) => row.customExtraction?.length)) {
        extractionAvailable = true;
        extractionChoice.hidden = false;
        buildHeaders();
      }
      syncSort();
      renderBody();
      return tableArea;
    },
  };
}
