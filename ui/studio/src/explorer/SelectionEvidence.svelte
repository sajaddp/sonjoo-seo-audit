<script>
  import { onDestroy, tick } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { api } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { download } from '../../../workbench/tools.js';
  import { coverageNote, quantity } from './coverage.js';
  import Icon from '../Icon.svelte';
  import DataTable from '../start/DataTable.svelte';
  import Choice from './Choice.svelte';
  import SiteDictionary from './SiteDictionary.svelte';
  import InventoryLink from './InventoryLink.svelte';
  import Topics from './Topics.svelte';

  let { endpoint, selection, address } = $props();
  const views = { anchors: 'Anchor totals', links: 'Link occurrences', 'link-ideas': 'Internal link suggestions',
    findings: 'Findings by rule', phrases: 'Phrase frequencies', editorial: 'Spelling and grammar', semantic: 'Semantic similarity' };
  const sections = { body: 'Visible body sample', headings: 'Headings' };
  const methods = { word: 'Word vectors', sentence: 'Sentence embeddings · MiniLM' };
  const rules = ['Spelling', 'Agreement', 'Repeated word'];
  const ignored = new SvelteSet();
  const limit = 25;
  let panel;
  let view = $state('anchors');
  let clearPlacement = $state();
  const regionHeaders = ['Scope', 'Page region', 'Occurrences', 'Distinct destinations', 'HTML', 'Rendered additions'];
  let placement = $state(null);
  const scopeName = value => t(value === 'internal' ? 'Internal links' : 'External links');
  const regionName = value => t(value === 'Other' ? 'Other area' : value);
  let quality = $state(''), kind = $state(''), search = $state('');
  let source = $state('body'), size = $state('2'), section = $state('body');
  let terms = $state(''), skipped = $state([]);
  let method = $state('word'), threshold = $state(0.7), reference = $state(''), includeQueries = $state(false);
  let topic = $state(), space, dictionary, suggest = $state(), analyze = $state();
  let status = $state('');
  let active = $state.raw(null);
  let result = $state.raw(null);
  let setup = $state(false);
  const editorial = $derived(view === 'editorial');
  const semantic = $derived(view === 'semantic');
  const ideas = $derived(view === 'link-ideas');
  const stacked = $derived(editorial || semantic || ideas || view === 'links');
  const headers = $derived(editorial ? result?.columns.slice(0, 6) : result?.columns);

  function stop() {
    active?.abort();
    active = null;
  }

  onDestroy(stop);

  async function cancel() {
    stop();
    status = t('Analysis cancelled.');
    await tick();
    (semantic ? analyze : suggest)?.focus();
  }

  function invalidate() {
    ignored.clear();
    stop();
    result = null;
    status = t('Select Review selection to apply these changes.');
  }

  export function showLinks() {
    if (active && (semantic || ideas || editorial)) return panel;
    if (view !== 'links') {
      view = 'links';
      placement = null;
      if (panel.open) refresh();
    }
    return panel;
  }

  export function refresh() {
    ignored.clear();
    space = topic = undefined;
    stop();
    result = null;
    setup = false;
    if (!panel.open) return;
    if (editorial) status = t('Select Review selection to check this text.');
    else if (ideas) status = t('Find destination titles and keyphrases in saved text. Only selected, indexable pages are compared.');
    else if (semantic) {
      setup = true;
      status = method === 'sentence'
        ? t('Analyze up to 4,096 saved body samples in English, Persian or Portuguese. Requires local MiniLM files.')
        : t('Compare saved body samples using your local word-vector index.');
    } else load();
  }

  async function selectRegion(row) {
    const previous = placement;
    placement = row;
    await load();
    await tick();
    if (view !== 'links' || document.activeElement !== document.body) return;
    if (row) clearPlacement?.focus();
    else Array.from(panel.querySelectorAll('[data-placement]')).find(button =>
      button.dataset.placement === previous.slice(0, 2).join(':'))?.focus();
  }

  function submit(event) {
    event.preventDefault();
    space = topic = undefined;
    load();
  }

  function reviewRequest() {
    return { method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ ...dictionary.current(), terms: terms.trim(), rules: skipped, ignored: [...ignored] }) };
  }

  function queryParams() {
    const query = new URLSearchParams(selection());
    query.set('view', view);
    if (view === 'phrases') {
      query.set('textSource', source);
      query.set('n', size);
    } else if (editorial) query.set('textSource', section);
    else if (semantic) {
      query.set('embedding', method);
      query.set('threshold', threshold);
      if (reference) query.set('reference', reference);
      if (space) query.set('space', space);
      if (topic) query.set('topic', topic);
    } else if (ideas) {
      if (includeQueries) query.set('queries', '1');
    } else if (view !== 'findings') {
      if (view === 'links' && placement) {
        query.set('linkScope', placement[0]);
        query.set('linkRegion', placement[1]);
      }
      if (quality) query.set('quality', quality);
      if (kind) query.set('linkType', kind);
      if (search) query.set('anchorSearch', search);
    }
    return query;
  }

  async function load(offset = 0) {
    stop();
    result = null;
    setup = false;
    if (editorial && skipped.length === rules.length) {
      status = t('Keep at least one check active.');
      return;
    }
    const request = active = new AbortController();
    const { signal } = request;
    status = semantic ? t('Analyzing saved text locally…') : t('Loading selected evidence…');
    let timer;
    async function progress() {
      if (active !== request) return;
      try {
        const data = await api(endpoint + '?view=semantic&progress=1', { signal });
        if (data && active === request) {
          const label = { reading: 'Reading saved pages', embedding: 'Processing samples', grouping: 'Grouping pages' };
          status = t(label[data.phase]) + ' · ' + quantity(data.pages);
        }
      } catch { /* The analysis request owns error reporting. */ }
      if (active === request) timer = setTimeout(progress, 1200);
    }
    if (semantic) timer = setTimeout(progress, 1200);
    try {
      const query = queryParams();
      const review = editorial ? reviewRequest() : {};
      const data = await api(endpoint + '?' + query + '&limit=' + limit + '&offset=' + offset, { ...review, signal });
      if (active !== request) return;
      const c = data.coverage;
      status = coverageNote(view, data, includeQueries);
      if (c.exact === false || (ideas && !c.measured)) return;
      if (semantic && c.clusters) {
        space = c.space;
        query.set('space', space);
      }
      query.set('export', 'csv');
      result = { ...data, offset, review, href: endpoint + '?' + query };
    } catch (error) {
      if (active === request && !signal.aborted) status = error.message;
    } finally {
      clearTimeout(timer);
      if (active === request) active = null;
    }
  }

  function ignore(row) {
    const key = [row[0], row[6], row[7], row[2]].join('|');
    if (ignored.size >= 100) { status = t('Restore ignored suggestions before skipping more than 100.'); return; }
    if (new Blob([result.review.body, JSON.stringify(key), ',']).size > 65536) {
      status = t('Review settings are full. Restore ignored suggestions to continue.');
      return;
    }
    ignored.add(key);
    load(result.offset && result.rows.length === 1 ? result.offset - limit : result.offset);
  }

  async function exportReview() {
    const current = result;
    try {
      const response = await fetch(current.href, current.review);
      if (!response.ok) throw new Error(t('Review export failed.'));
      download('editorial.csv', await response.text());
    } catch (error) { if (current === result) status = error.message; }
  }
</script>

<details class="investigation-disclosure" id="selection-evidence" bind:this={panel} ontoggle={refresh}>
  <summary><span>{t('Content, links and segment findings')}</span><Icon name="chevronDown" size={15}/></summary>
  <div class="investigation-disclosure-body">
    <div class="investigation-stack">
      <Choice label="Evidence for selected URLs" id="selection-view" options={views} bind:value={view} onchange={() => { placement = null; refresh(); }}/>
      {#if view === 'links' || view === 'anchors'}
        <form class="investigation-filter-fields" onsubmit={submit}>
          <div class="field investigation-field">
            <label for="selection-search">{t('Anchor or URL contains')}</label>
            <input id="selection-search" type="search" maxlength="200" bind:value={search}/>
          </div>
          <Choice label="Assessment" id="selection-quality" bind:value={quality}
            options={{ '': 'Any assessment', empty: 'Empty', generic: 'Generic', other: 'Other', unassessed: 'Unassessed' }}/>
          <Choice label="Link type" id="selection-type" bind:value={kind} options={{ '': 'All links', follow: 'Follow', nofollow: 'Nofollow' }}/>
          <button type="submit">{t('Filter links')}</button>
        </form>
        {#if view === 'links' && placement}
          <div class="row"><strong>{scopeName(placement[0])} · {regionName(placement[1])}</strong>
            <button type="button" bind:this={clearPlacement} onclick={() => selectRegion(null)}>{t('All regions')}</button>
          </div>
        {/if}
      {:else if view === 'phrases'}
        <div class="investigation-filter-fields">
          <Choice label="Text source" id="phrase-source" bind:value={source} onchange={refresh}
            options={{ body: sections.body, title: 'Title', headings: sections.headings, anchors: 'Internal link anchors' }}/>
          <Choice label="Words per phrase" id="phrase-length" bind:value={size} onchange={refresh}
            options={{ 1: '1', 2: '2', 3: '3', 4: '4', 5: '5' }}/>
        </div>
      {:else if semantic}
        <form class="investigation-stack" onsubmit={submit}>
          <div class="investigation-filter-fields">
            <Choice label="Local model" id="topic-method" options={methods} bind:value={method} onchange={refresh}/>
            <div class="field investigation-field">
              <label for="topic-url">{t('Compare with')}</label>
              <input type="url" id="topic-url" dir="ltr" placeholder={t('Optional selected URL')} bind:value={reference} oninput={refresh}/>
            </div>
            <div class="field investigation-field">
              <label for="topic-threshold">{t('Cosine threshold')}</label>
              <input type="number" id="topic-threshold" min="0" max="1" step="0.01" required bind:value={threshold} oninput={refresh}/>
            </div>
            <div class="investigation-filter-actions">
              <button type="submit" disabled={!!active} bind:this={analyze}>{t('Analyze selection')}</button>
              {#if active}<button type="button" onclick={cancel}>{t('Cancel analysis')}</button>{/if}
            </div>
          </div>
        </form>
      {:else if ideas}
        <form class="investigation-filter-actions" onsubmit={submit}>
          <label><input type="checkbox" bind:checked={includeQueries} onchange={refresh}/> {t('Include saved Search Console queries')}</label>
          <button type="submit" bind:this={suggest} disabled={!!active}>{t('Find link suggestions')}</button>
          {#if active}<button type="button" onclick={cancel}>{t('Cancel analysis')}</button>{/if}
        </form>
      {/if}
      <form class="investigation-stack" hidden={!editorial} onsubmit={submit}>
        <div class="investigation-filter-fields">
          <Choice label="Review text" id="editorial-source" options={sections} bind:value={section} onchange={invalidate}/>
          <div class="field investigation-field">
            <label for="editorial-terms">{t('Ignore words (optional)')}</label>
            <input id="editorial-terms" maxlength="512" placeholder={t('Words separated by commas')} dir="auto" spellcheck="false" bind:value={terms} oninput={invalidate}/>
          </div>
          <button type="submit">{t('Review selection')}</button>
        </div>
        <div class="row">
          {t('Skip checks')}
          {#each rules as rule}<label><input type="checkbox" value={rule} bind:group={skipped} onchange={invalidate}/> {t(rule)}</label>{/each}
          {#if ignored.size}<button type="button" onclick={() => { ignored.clear(); load(); }}>{t('Restore ignored suggestions')}</button>{/if}
        </div>
        <small class="muted">{t('Local suggestions for English, Persian, Portuguese, Arabic, Spanish, Turkish and Russian. Only the declared language is checked. No score changes.')}</small>
        <SiteDictionary bind:this={dictionary} {address} {invalidate}/>
      </form>
      <p role="status" class="muted">{status}</p>
      <div>
        {#if setup}
          <a href="https://sajaddehshiri.ir/sonjoo-seo-audit/features/content-links-schema/#analyze-content-in-a-segment" target="_blank" rel="noreferrer">{t('Set up local models')}</a>
        {/if}
        {#if result && semantic && result.coverage.clusters}
          <Topics coverage={result.coverage} model={t(methods[method])} {topic} select={id => { topic = id; load(); }}/>
        {/if}
        {#if view === 'links' && result?.coverage.regions?.length}
          <h4>{t('Links by page region')}</h4>
          <details>
            <summary>{t('How links are counted')}</summary>
            <p class="muted">{t('Each destination counts once per region. Rendered additions exclude matching HTML links. Unknown means placement was not recorded.')}</p>
          </details>
          <div class="content-evidence">
          <DataTable label={t('Links by page region')} headers={regionHeaders}>
            {#each result.coverage.regions as row}
              <tr>
                <td><span class="evidence-label" aria-hidden="true">{t('Scope')}</span>{scopeName(row[0])}</td>
                <td><span class="evidence-label" aria-hidden="true">{t('Page region')}</span>
                  {#if placement}{regionName(row[1])}
                  {:else}<button type="button" class="inline-action" data-placement={row.slice(0, 2).join(':')} onclick={() => selectRegion(row)}
                    aria-label={regionName(row[1]) + ' · ' + scopeName(row[0])}>{regionName(row[1])}</button>{/if}
                </td>
                {#each row.slice(2) as count, i}
                  <td><span class="evidence-label" aria-hidden="true">{t(regionHeaders[i+2])}</span>{quantity(count)}</td>
                {/each}
              </tr>
            {/each}
          </DataTable>
          </div>
        {/if}
        {#if result?.total}
          <div class={{ 'content-evidence': stacked }}>
            <DataTable {headers} label={t(views[view])}>
              {#each result.rows as row}
                <tr>
                  {#each headers as label, index}
                    {const cell = $derived(row[index])}
                    <td>
                      {#if stacked}<span class="evidence-label" aria-hidden="true">{t(label)}</span>{/if}
                      {#if (ideas && index < 2) || (!index && (semantic || editorial))}
                        <InventoryLink url={cell}/>
                      {:else if (view === 'links' || view === 'anchors') && index === 1}
                        {t(cell.charAt(0).toUpperCase() + cell.slice(1))}
                      {:else if view === 'links' && (index === 2 || index === 3)}
                        <bdi dir="ltr">{cell}</bdi>
                      {:else if view === 'links' && index >= 6}
                        {index === 6 ? scopeName(cell) : index === 7 ? cell === 'html' ? 'HTML' : t('Rendered') : regionName(cell)}
                      {:else if ideas}
                        <bdi>{index === 4 || index >= 6 ? t(cell) : cell}</bdi>
                      {:else if editorial && index === 5}
                        <div>
                          <bdi lang={row[1]}>{cell}</bdi>
                          <button type="button" class="lib-small-button" onclick={() => ignore(row)}
                            aria-label={t('Ignore once · {word} · part {part}, byte {byte}', { word: row[3], part: row[6], byte: row[7] })}>{t('Ignore once')}</button>
                        </div>
                      {:else if (editorial && index >= 3) || (semantic && index === 8)}
                        <bdi lang={editorial ? row[1] : row[5]}>{cell}</bdi>
                      {:else}{!index && !cell ? t('(empty)') : cell}{/if}
                    </td>
                  {/each}
                </tr>
              {/each}
            </DataTable>
          </div>
          <div class="investigation-filter-actions">
            <button type="button" disabled={!result.offset} onclick={() => load(result.offset - limit)}>{t('Previous evidence')}</button>
            <button type="button" disabled={result.offset + limit >= result.total} onclick={() => load(result.offset + limit)}>{t('Next evidence')}</button>
            {#if editorial}
              <button type="button" onclick={exportReview}>{t('Download evidence CSV')}</button>
            {:else}
              <a class="investigation-download" href={result.href}>{t('Download evidence CSV')}</a>
            {/if}
          </div>
        {/if}
      </div>
    </div>
  </div>
</details>
