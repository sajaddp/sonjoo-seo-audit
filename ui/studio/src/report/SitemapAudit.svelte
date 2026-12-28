<script>
  import { t } from '../../../workbench/locale.js';
  import { download } from '../../../workbench/tools.js';
  import SummaryFacts from './SummaryFacts.svelte';

  let { membership, sitemap } = $props();
  const dirs = $derived(sitemap?.directories);

  function exportDirectory(group) {
    download('sitemap-directory.json', JSON.stringify(group, null, 2), 'application/json');
  }
</script>

<section class="report-example">
  <h3>{t('Sitemap audit')}</h3>
  {#if dirs}
    <details class="report-disclosure">
      <summary>{t('Declared sitemap directories')}</summary>
      <p>{dirs.distinct} distinct URLs · {dirs.duplicates} duplicate entries · {dirs.invalid} invalid ·
        Showing {dirs.groups.length} of {dirs.total} directories. Crawl outcomes are separate.</p>
      {#each dirs.groups as group}
        <details class="report-disclosure">
          <summary>{group.folder} · {group.distinct}{t(' URLs')}</summary>
          <p>Estimated type · {group.estimatedType} · Duplicate entries · {group.duplicates}</p>
          <p>{group.members.length} of {group.distinct} declared URLs{group.membersLimited ? ' · Limited sample' : ''}</p>
          <pre>{group.members.join('\n')}</pre>
          <button type="button" onclick={() => exportDirectory(group)}>
            {t(group.membersLimited ? 'Export group sample' : 'Export directory URLs')}
          </button>
        </details>
      {/each}
    </details>
  {/if}
  <p>{t('Only listed URLs were scheduled. Link reachability and orphan status were not assessed.')}</p>
  <SummaryFacts items={[
    [t('Sitemap collection'), sitemap?.complete ? t('Complete') : t('Incomplete')],
    [t('Indexable'), membership.indexable], [t('Missing (404 or 410)'), membership.missing],
    [t('Redirects'), membership.redirected], [t('Non-indexable'), membership.nonIndexable],
    [t('Unknown or unmeasured'), membership.unknown], [t('Out-of-scope entries'), sitemap?.outOfScopeEntries],
  ]}/>
  {#if sitemap?.gaps?.length || sitemap?.issues?.length}
    <details class="report-disclosure">
      <summary>{t('Sitemap collection details')}</summary>
      <pre>{JSON.stringify({ gaps: sitemap.gaps, issues: sitemap.issues }, null, 2)}</pre>
    </details>
  {/if}
</section>
