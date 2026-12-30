<script>
  import { t } from '../../../workbench/locale.js';
  import Icon from '../Icon.svelte';
  import MapViews from '../MapViews.svelte';
  import { issueNames, indexabilityNames, quantity } from './model.js';

  let { data, mode, distance, depthLabel, segments, fields, search, expanded, hasNodes, changeMode, toggle, setFilter, clear, find } = $props();
  const findings = [
    ['broken', 'brokenTargets', 'Recorded links to URLs that returned an error'],
    ['orphan', 'orphanCandidates', 'No incoming links from the pages checked'],
    ['unmeasured', 'unmeasured', 'Discovered but without a measured page'],
  ];
  const statuses = [
    ['', t('Any status')], ['2xx', t('2xx Success')], ['3xx', t('3xx Redirect')], ['4xx', t('4xx Client error')],
    ['5xx', t('5xx Server error')], ['none', t('No HTTP response')],
  ];
  const graph = $derived(!!data?.coverage.graphAvailable);
  const folders = $derived(data?.groups ?? []);
  const distances = $derived((distance ? data?.linkDistances : data?.depths) ?? []);
  const groupCount = $derived(distance ? data?.linkDistanceCount : data?.depthCount);
  const farthest = $derived(groupCount === distances.length && distances.length > 8
    ? distances.findLast(entry => entry.depth != null) : null);
  const levels = $derived(farthest ? [...distances.slice(0, 7), farthest] : distances.slice(0, 8));
  const maximum = $derived(Math.max(1, ...levels.map(entry => entry.count)));
  const label = $derived(t(distance ? 'URLs by link distance' : 'URLs by recorded depth'));
  const active = $derived(Object.values(fields).filter(Boolean).length);
  let custom = $state();

  function customDepth() {
    if (!custom.value || !custom.reportValidity()) return;
    setFilter('depth', String(custom.valueAsNumber));
    custom.value = '';
  }
</script>

{#snippet dropdown(key, id, name, options)}
  <div class="field">
    <label for={id}>{name}</label>
    <select {id} value={fields[key]} onchange={event => setFilter(key, event.currentTarget.value)}>
      {#each options as [value, text]}<option {value}>{text}</option>{/each}
      {#if fields[key] && !options.some(([value]) => value === fields[key])}
        <option value={fields[key]}>{fields[key]}</option>
      {/if}
    </select>
  </div>
{/snippet}

<div class="architecture-overview" hidden={!data}>
  <div class="architecture-findings">
    {#each findings as [key, field, title]}
      {const disabled = $derived(key !== 'unmeasured' && !graph)}
      <button type="button" {disabled} title={t(title)} aria-pressed={key === fields.issue} data-finding={key}
        onclick={() => setFilter('issue', fields.issue === key ? '' : key)}>
        <span>{issueNames[key]}</span><strong>{disabled ? '—' : quantity(data?.summary[field])}</strong>
      </button>
    {/each}
  </div>
  <div class="architecture-depth" role="group" aria-label={label} hidden={!levels.length}>
    <span>{label}<small>{t(farthest ? 'First 7 groups and deepest level' : groupCount > 8 ? 'First 8 groups' : 'Entire audit')}</small></span>
    <div>
      {#each levels as entry (entry.depth)}
        {const key = $derived(String(entry.depth ?? 'unknown'))}
        {const total = $derived(quantity(entry.count))}
        {const unit = $derived(entry.count === 1 ? 'URL' : t('URLs'))}
        {const value = $derived(entry.depth == null ? t('Unknown') : distance
          ? t(entry.depth === 1 ? '{count} click' : '{count} clicks', { count: quantity(entry.depth) }) : t('Depth ') + quantity(entry.depth))}
        <button type="button" aria-pressed={fields.depth === key} title={total + ' ' + unit + ' · ' + value} data-depth={key}
          onclick={() => setFilter('depth', fields.depth === key ? '' : key)}>
          <strong>{total}</strong><span class="sr-only">{unit}</span>
          <span class="bucket-track" aria-hidden="true"><span class="bucket-line" style:height={entry.count ? 'max(1px, ' + 100 * entry.count / maximum + '%)' : '0'}></span></span>
          <span>{value}</span>
        </button>
      {/each}
    </div>
  </div>
</div>

<div class="architecture-controls">
  <div class="architecture-toolbar">
    <form class="architecture-search" role="search" aria-label={t('Search site architecture')} onsubmit={event => { event.preventDefault(); find(search, true); }}>
      <input id="architecture-search" type="search" autocomplete="off" maxlength="200" value={search}
        aria-label={t('Search URLs')} placeholder={t('URL or page title')} oninput={event => find(event.currentTarget.value)}/>
    </form>
    <button type="button" aria-controls="architecture-filters" aria-expanded={expanded} onclick={toggle}>
      <span>{t('Filters')}</span><span>{active || ''}</span><Icon name="chevronDown" size={15}/>
    </button>
  </div>
  <div id="architecture-filters" hidden={!expanded}>
    <div class="architecture-filter-fields">
      {@render dropdown('group', 'architecture-group', t('URL folder'), [['', t('All folders')],
        ...folders.map(({ key, label, count }) => [key, label + ' (' + quantity(count) + ')'])])}
      {@render dropdown('depth', 'architecture-depth', depthLabel, [['', t(distance ? 'Any distance' : 'Any recorded depth')],
        ...distances.map(({ depth, count }) => [String(depth ?? 'unknown'), (depth == null ? t('Unknown') : quantity(depth)) + ' (' + quantity(count) + ')'])])}
      <div class="field" hidden={!(groupCount > distances.length)}>
        <label for="architecture-other-depth">{t(distance ? 'Enter another distance' : 'Enter another recorded depth')}</label>
        <input id="architecture-other-depth" type="number" min="0" step="1" inputmode="numeric" bind:this={custom} onchange={customDepth}/>
      </div>
      {@render dropdown('statusClass', 'architecture-http', t('HTTP status'), statuses)}
      {@render dropdown('indexability', 'architecture-indexability', t('Indexability'), [['', t('Any outcome')], ...Object.entries(indexabilityNames)])}
      {@render dropdown('issue', 'architecture-issue', t('Finding'), [['', t('Any finding')],
        ...Object.entries({ ...issueNames, deep: distance ? issueNames.deep : t('Recorded depth 4 or more') })])}
      {@render dropdown('segment', 'architecture-segment', t('Saved segment'), [['', t('All URLs')],
        ...segments.map((entry, index) => [String(index), entry.name])])}
      <div class="field">
        <label for="architecture-crawl-depth">{t('Scheduling depth')}</label>
        <input id="architecture-crawl-depth" type="number" min="0" max="10000" step="1" value={fields.schedulingDepth}
          onchange={event => setFilter('schedulingDepth', event.currentTarget.value)}/>
      </div>
      <button type="button" onclick={() => { custom.value = ''; clear(); }}>{t('Clear filters')}</button>
    </div>
    {#if data?.groupCount > folders.length}
      <p class="muted">{t('Showing {shown} of {count} folders. Search for a folder path to find other URLs.', { shown: quantity(folders.length), count: quantity(data.groupCount) })}</p>
    {/if}
  </div>
  <div><MapViews active={mode} recorded={!distance} force={graph} network={graph && hasNodes} onchange={changeMode}/></div>
</div>
