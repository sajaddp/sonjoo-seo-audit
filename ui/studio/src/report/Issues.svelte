<script>
  import { flushSync, onMount, untrack } from 'svelte';
  import { t, isolateLtr } from '../../../workbench/locale.js';
  import { api, affectedReach, classificationLabels, repairName } from '../../../workbench/core.js';
  import Icon from '../Icon.svelte';
  import Detail from './Detail.svelte';
  import RepairMatrix from './RepairMatrix.svelte';
  import { repairExposure } from '../../../workbench/search-insights.js';
  import { pageShare, statusLabels, findingHash, fixHash, priorityTitle, needsReview, defaultClass, severityBreakdown, searchable, decodeHash, reportSection } from './rules.js';

  // Each tab belongs to one immutable audit.
  let props = $props();
  const { context, entries, fixes, fixQueue, linkFix, evidence } = untrack(() => props);
  const pageSize = 16;
  const redirects = context.result.extras?.crawlIndex?.coverage?.redirects;
  const caps = (context.result.scoreCap ?? context.result.extras?.scoreCap)?.caps ?? [];
  const limit = caps.filter(cap => Number.isFinite(cap.ceiling))
    .reduce((lowest, cap) => lowest && lowest.ceiling <= cap.ceiling ? lowest : cap, null);
  const breakdown = context.result.reportSummary?.lostPointsByCategory ?? [];
  const byRule = new Map(entries.map((entry) => [entry.id, entry]));
  const { fixesByRule } = context;
  const source = fixQueue ? fixes.map((fix, index) => ({
    row: {}, categoryId: fix.categoryId, ...byRule.get(fix.ruleId), id: fix.ruleId, status: fix.status, rank: index + 1,
    classification: defaultClass[fix.status] && (fix.classification ?? byRule.get(fix.ruleId)?.classification ?? defaultClass[fix.status]),
    name: t(repairName(fix)), categoryName: t(fix.categoryName),
    haystack: (fix.affectedRuleIds ?? [fix.ruleId]).map(id => byRule.get(id)?.haystack ?? searchable(fix.evidencePageUrl ?? '')).join(' '),
  })) : entries;
  const options = new Map(source.filter(entry => entry.categoryId).map(entry => [entry.categoryId, entry.categoryName]));
  const categories = [...options].sort((a,b) => a[1].localeCompare(b[1]));
  const statuses = fixQueue
    ? [['all',t('All outcomes')],['fail',t('Failures')],['warn',t('Warnings')]]
    : [['issues',t('Failed or warned')],['all',t('All rules')],['fail',t('Failures')],['warn',t('Warnings')],
      ...['pass','not-measured','not-applicable','unknown-applicability','advisory'].map(value => [value,t(statusLabels[value])])];
  const narrow = matchMedia('(max-width: 920px)');
  const defaultStatus = 'all';
  let matrix = $state();
  let search = $state(''), category = $state(''), status = $state('all'), classification = $state('');
  let sort = $state(''), loading = $state(false), note = $state(''), filterNote = $state(false);
  let exposure = $state.raw(), performance;
  let offset = $state(0), selected = $state(''), missing = $state(false), active = $state(false);
  let matching = $state.raw([]);
  let items, inspector, searchInput, back = $state();
  const showing = $derived(matching.slice(offset,offset+pageSize));
  let filtersOpen = $state(false);
  const filterCount = $derived([category, classification, status !== defaultStatus, sort].filter(Boolean).length);
  const clearDisabled = $derived(!filterCount && !searchable(search));
  const label = fixQueue ? fixes.some(needsReview) ? 'issues' : 'fixes' : 'rules';
  const noun = $derived(matching.length === 1 ? label === 'issues' ? 'issue' : 'fix' : label);

  const currentTab = () => reportSection(decodeHash())[0] === (fixQueue ? 'fix-queue' : 'report-findings');

  async function sortRepairs(value) {
    sort = value;
    loading = true;
    note = '';
    if (sort) {
      note = t('Opening Search Console data…');
      try {
        performance ??= (await api(context.base + '/crawl?view=search-repairs')).performance;
        if (sort !== value) return;
        if (!performance?.repairs) {
          sort = '';
          note = t('Search Console and full page evidence are required.');
        } else {
          exposure ??= repairExposure(performance, fixes);
          note = [performance.source, t('Critical issues stay first. Unmatched pages have unknown traffic.'), performance.note].join(' ');
        }
      } catch (error) {
        if (sort !== value) return;
        sort = '';
        note = error.message;
      } finally { loading = false; }
    } else loading = false;
    applyFilters();
  }
  function rememberFilters() {
    if (!currentTab()) return;
    // Keep searches scoped to this history entry and out of shared URLs.
    const hash = decodeHash();
    const detail = fixQueue ? hash.startsWith('fix-') && hash !== 'fix-queue' : hash.startsWith('finding-');
    const href = detail && selected ? (fixQueue ? fixHash(selected) : findingHash(selected)) : location.hash;
    history.replaceState({ investigation: { search, category, classification, status, offset, selected } }, '', href);
  }
  function changePage(step) {
    offset += step * pageSize;
    renderList();
    rememberFilters();
    flushSync();
    items.scrollTop = 0;
    const first = items.querySelector('.report-issue-row');
    first?.focus({ preventScroll: true });
    first?.scrollIntoView({ block: 'center' });
  }
  function reset() {
    search = category = classification = sort = note = '';
    status = defaultStatus;
    applyFilters();
    searchInput.focus();
  }

  function applyFilters() {
    filterNote = false;
    if (!fixQueue && location.hash.startsWith('#report-findings?')) {
      const current = new URLSearchParams(location.hash.split('?')[1]);
      if (search || (current.get('status') ?? defaultStatus) !== status || (current.get('category') ?? '') !== category
        || (current.get('classification') ?? '') !== classification) {
        history.replaceState(null, '', '#report-findings');
      }
    }
    calculate();
    offset = 0;
    if (!matching.some((entry) => entry.id === selected)) {
      selected = '';
      if (currentTab() && decodeHash().startsWith(fixQueue ? 'fix-' : 'finding-')) history.replaceState(null, '', fixQueue ? '#fix-queue' : '#report-findings');
    }
    renderList();
    rememberFilters();
  }

  function calculate() {
    const query = searchable(search);
    const direct = [];
    const pageMatches = [];
    for (const entry of source) {
      if (classification && classification !== entry.classification) continue;
      if (category && entry.categoryId !== category) continue;
      if (status === 'issues' ? !['fail', 'warn'].includes(entry.status)
        : status !== 'all' && entry.status !== status) continue;
      if (!query || entry.haystack?.includes(query) || searchable(entry.name).includes(query)
          || needsReview(fixesByRule.get(entry.id)) && 'needs verification'.includes(query)) direct.push(entry);
      else if (entry.pageText?.includes(query)) pageMatches.push(entry);
    }
    // A common sample URL (for example /broken) should not drown out an exact issue match.
    matching = direct.length ? direct : pageMatches;
    if (sort && exposure) {
      const traffic = entry => {
        const score = exposure.scores.get(entry.id);
        return score?.pages.length ? score[sort] : -1;
      };
      const critical = entry => Number(Boolean(fixesByRule.get(entry.id)?.priorityReason));
      matching.sort((a, b) => critical(b) - critical(a) || traffic(b) - traffic(a));
    }
    matrix?.reset();
  }

  function renderList() {
    if (!showing.some(entry => entry.id === selected)) selected = showing[0]?.id ?? '';
    if (!fixQueue) linkFix(fixesByRule.has(selected) ? fixHash(fixesByRule.get(selected).ruleId) : '#fix-queue');
    if (!selected) active = false;
  }

  function restoreFilters(saved) {
    search = saved?.search ?? '';
    const unavailable = saved?.category && !options.has(saved.category);
    filterNote = !!unavailable;
    category = unavailable ? '' : saved?.category ?? '';
    classification = saved?.classification ?? '';
    status = saved?.status ?? defaultStatus;
    selected = saved?.selected ?? '';
    calculate();
    offset = saved?.offset < matching.length ? saved.offset : 0;
    renderList();
  }
  restoreFilters(history.state?.investigation);
  function restore(event) {
    const saved = event.state?.investigation;
    if (saved && currentTab()) restoreFilters(saved);
  }
  onMount(() => {
    function resize({ matches }) {
      if (!matches || !selected || active || !inspector.contains(document.activeElement)) return;
      active = true;
      history.replaceState(history.state, '', fixQueue ? fixHash(selected) : findingHash(selected));
    }
    narrow.addEventListener('change',resize);
    return () => narrow.removeEventListener('change',resize);
  });

  export function select(ruleId, focus, hash) {
    if (hash === 'fix-queue?all') {
      history.replaceState(null, '', '#fix-queue');
      search = category = classification = selected = '';
      status = defaultStatus;
      applyFilters();
    }
    if (!fixQueue && hash.startsWith('report-findings?') && !history.state?.investigation) {
      const filters = new URLSearchParams(hash.slice(hash.indexOf('?') + 1));
      search = '';
      classification = filters.get('classification') ?? '';
      category = filters.get('category') ?? '';
      if (!options.has(category)) category = '';
      status = filters.get('status') ?? 'all';
      applyFilters();
    }
    if (fixQueue && ruleId) ruleId = fixesByRule.get(ruleId)?.ruleId ?? ruleId;
    const wanted = ruleId && source.find((entry) => entry.id === ruleId);
    const wasMissing = missing;
    missing = Boolean(ruleId && !wanted);
    if (missing) {
      active = false;
      return false;
    }
    if (!ruleId) {
      const wasActive = active;
      active = false;
      if (!wasActive || !narrow.matches || !focus) return false;
      flushSync();
      const opener = items.querySelector('[aria-current]');
      if (!opener) return false;
      opener.focus({ preventScroll: true });
      opener.scrollIntoView({ block: 'center' });
      return true;
    }
    let position = matching.findIndex((entry) => entry.id === ruleId);
    if (position === -1) {
      search = '';
      category = classification = '';
      status = 'all';
      calculate();
      position = matching.findIndex((entry) => entry.id === ruleId);
    }
    if (position === -1) return false;
    const nextOffset = Math.floor(position / pageSize) * pageSize;
    const changed = selected !== ruleId || offset !== nextOffset || wasMissing;
    if (changed) {
      offset = nextOffset;
      selected = ruleId;
      renderList();
    }
    active = true;
    rememberFilters();
    flushSync();
    const selectedHeading = inspector.querySelector('.report-issue-details > h3');
    if (focus && selectedHeading && (changed || !inspector.contains(document.activeElement))) {
      selectedHeading.focus({ preventScroll: true });
      (narrow.matches ? back : selectedHeading).scrollIntoView({
        block: narrow.matches ? 'start' : 'nearest',
      });
    }
    return true;
  }
</script>

<svelte:window onpopstate={restore}/>
<h2 class="sr-only">{fixQueue ? priorityTitle(fixes) : t('All checks')}</h2>
{#if missing}
  <p class="report-snapshot-note" role="status">{t(fixQueue ? 'This fix is unavailable in this report. Choose a fix below.' : 'This finding is unavailable in this report. Choose a rule below.')}</p>
{/if}
{#if fixQueue && redirects?.targets}
  <a href="#crawl-explorer">{t('{pages} referring pages · {targets} redirecting destinations · Review redirecting links in Pages',
    {pages:redirects.referrers,targets:redirects.targets})}</a>
{/if}
{#if fixQueue && limit}<p class="report-snapshot-note">{t('Foundational score ceiling')} {limit.ceiling}/100. {limit.reason || ''}</p>{/if}
{#if filterNote}<p class="report-snapshot-note" role="status">{t('The selected category is unavailable in this audit. Showing all categories with your other filters.')}</p>{/if}
<div class="report-workbench" data-has-entries={showing.length ? '' : undefined} data-detail-active={active ? '' : undefined} data-missing-issue={missing?'':undefined}>
  <section class="report-issue-filter" aria-label={t(fixQueue?'Filter repairs':'Filter findings')}>
    <label class="field"><span>{t(!fixQueue ? 'Search findings' : label === 'issues' ? 'Search prioritized issues' : 'Search prioritized fixes')}</span>
      <input type="search" maxlength="300" bind:this={searchInput} value={search} placeholder={t('Rule, URL, status code or message')} oninput={e => {search=e.currentTarget.value; applyFilters();}}/></label>
    <button class="inline-action issue-filter-toggle" aria-expanded={filtersOpen} onclick={() => filtersOpen = !filtersOpen}>
      <Icon name="settings" size={16}/>{t('Filters')} {#if filterCount}({filterCount}){/if}
      <Icon name="chevronDown" size={16}/>
    </button>
    <label class="field"><span>{t('Category')}</span>
      <select value={category} onchange={e => {category=e.currentTarget.value;applyFilters();}}>
        <option value="">{t('All categories')}</option>
        {#each categories as [value,name]}<option {value}>{name}</option>{/each}
      </select></label>
    <label class="field"><span>{t('Status')}</span>
      <select value={status} onchange={e => {status=e.currentTarget.value;applyFilters();}}>
        {#each statuses as [value,name]}<option {value}>{name}</option>{/each}
      </select></label>
    <label class="field"><span>{t('Classification')}</span>
      <select value={classification} onchange={e => {classification=e.currentTarget.value;applyFilters();}}>
        <option value="">{t('All classes')}</option>
        {#each Object.entries(classificationLabels) as [value,name]}<option {value}>{name}</option>{/each}
      </select></label>
    {#if fixQueue && fixes.length}
      <label class="field"><span>{t('Sort repairs by')}</span>
        <select value={sort} disabled={loading} onchange={e => sortRepairs(e.currentTarget.value)}>
          <option value="">{t('Priority')}</option><option value="clicks">{t('Clicks')}</option><option value="impressions">{t('Impressions')}</option>
        </select></label>
    {/if}
    <button class="inline-action" disabled={clearDisabled} onclick={reset}>{t('Reset filters')}</button>
    {#if note}<p class="muted" role="status">{note}</p>{/if}
    {#if fixQueue && fixes.length}
      <RepairMatrix bind:this={matrix} {fixes} estimates={context.estimates} rows={matching.map(entry=>fixesByRule.get(entry.id))}/>
    {/if}
  </section>
  <section class="report-issue-index" aria-label={t(fixQueue?'Priority fixes':'Rules')}>
    <p class="muted report-list-count" role="status">{matching.length > pageSize
      ? t('{range} of {count} ' + label, {range:isolateLtr((offset+1)+'–'+(offset+showing.length)), count:matching.length})
      : fixQueue ? t('{count} prioritized '+noun,{count:matching.length}) : t('{count} of {total} rules shown',{count:matching.length,total:entries.length})}</p>
    <ul class="report-issue-list" bind:this={items} hidden={!showing.length}>
      {#each showing as entry,i (entry.id)}
        {const fix = $derived(fixesByRule.get(entry.id))}
        {const position = $derived(sort ? offset+i+1 : entry.rank)}
        {const score = $derived(sort && exposure?.scores.get(entry.id))}
        {const distribution = $derived(severityBreakdown(entry.row,fixQueue || fix?.targetScope === 'site' ? fix : null))}
        <li><a class="report-issue-row" href={fixQueue?fixHash(entry.id):findingHash(entry.id)} aria-current={entry.id === selected && !missing ? 'true' : undefined}>
          {#if fixQueue && fix}<span class="report-issue-rank" aria-label={t('Priority ')+position}>{position}</span>{/if}
          <span class="report-issue-row-main"><strong>{entry.name}</strong>
            <small>{needsReview(fix)?t('Needs verification'):entry.categoryName}{entry.classification && entry.classification !== defaultClass[entry.status] ? ' · '+classificationLabels[entry.classification] : ''}</small>
            {#if score}<small>{t('Matched pages')} · {score.pages.length} / {fix.affectedUrls ?? '—'}{score.pages.length ? ' · '+score[sort]+' '+t(sort === 'clicks'?'Clicks':'Impressions') : ''}</small>{/if}
          </span>
          {#if !needsReview(fix)}
            {#if distribution}<small class="report-issue-distribution">{distribution}</small>
            {:else}<span class="report-chip" data-tone={entry.status}>{t(statusLabels[entry.status]) ?? entry.status ?? '—'}</span>{/if}
          {/if}
          {#if fixQueue && fix}{const share = $derived(pageShare(entry.row,fix))}
            <small class="report-issue-points"><span>{affectedReach(fix)}</span>
              {#if share}<br/>{t('Pages measured')} <bdi dir="ltr">{entry.row.pageReach.measured} · {share}</bdi>
              {:else if byRule.has(entry.id) && fix.targetScope !== 'site' && !(fix.affectedRuleIds?.length > 1)}<br/>{t('Share of measured pages')} · {t('Unavailable')}{/if}
            </small>{/if}
        </a></li>
      {/each}
    </ul>
    <nav class="row report-pagination" aria-label={t(fixQueue?'Prioritized fix pages':'Finding pages')} hidden={matching.length <= pageSize}>
      <button class="button" disabled={offset <= 0} onclick={()=>changePage(-1)}>{t(fixQueue?'Previous fixes':'Previous rules')}</button>
      <button class="button" disabled={offset+pageSize >= matching.length} onclick={()=>changePage(1)}>{t(fixQueue?'Next fixes':'Next rules')}</button>
    </nav>
  </section>
  <section class="report-inspector" bind:this={inspector} aria-label={t('Rule evidence')}>
    {#if selected}
      <a class="button report-issue-back" bind:this={back} href={fixQueue?'#fix-queue':'#report-findings'}>{t(fixQueue?'Back to fixes':'Back to all checks')}</a>
      {#key selected}
        {const entry = $derived(showing.find(item=>item.id===selected))}
        {const fix = $derived(fixesByRule.get(selected))}
        {#if fix?.targetScope === 'inventory'}
          <div class="report-issue-details">
            <h3 tabindex="-1">{entry.name}</h3>
            <div class="row report-issue-meta"><strong>{t('Needs verification')}</strong><span>{affectedReach(fix)}</span></div>
            {#if fix.evidencePageUrl}<p>{t('Sample URL')} · <bdi dir="ltr">{fix.evidencePageUrl}</bdi></p>{/if}
            <p>{t(fix.evidence)}</p>
            <p>{t(fix.recommendation)}</p>
            {#if context.architectureAvailable}
              <a class="button" href="#crawl-explorer?indexability=robots-blocked">{t('View blocked URLs')}</a>
            {/if}
          </div>
        {:else}
          <Detail {context} {entry} {fixQueue} {evidence} fix={fixQueue || needsReview(fix) ? fix : null}
            traffic={()=>sort && exposure && fix ? exposure.detail(fix,sort) : null}/>
        {/if}
      {/key}
    {:else}
      <div class="empty-state"><h3>{t(fixQueue ? clearDisabled ? 'No prioritized fixes' : 'No matching fixes' : 'No findings match these filters')}</h3>
        <p>{t(fixQueue && clearDisabled?'Review All checks for everything Sonjoo measured.':'Change the search or reset your filters.')}</p>
        {#if fixQueue && clearDisabled}<a class="button" href="#report-findings">{t('Open all checks')}</a>{/if}
      </div>
    {/if}
  </section>
</div>
{#if fixQueue && breakdown.length}
  <details class="report-disclosure"><summary>{t('Estimated points lost by category')}</summary>
    <dl class="report-small-facts">{#each breakdown as row}<div><dt>{row.categoryName}</dt><dd>{row.estimatedPoints} {t('pts')}</dd></div>{/each}</dl>
  </details>
{/if}
