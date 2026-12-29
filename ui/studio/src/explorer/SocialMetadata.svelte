<script>
  import { tick, onDestroy } from 'svelte';
  import Icon from '../Icon.svelte';
  import DataTable from '../start/DataTable.svelte';
  import { t, isolateLtr, language } from '../../../workbench/locale.js';
  import { api } from '../../../workbench/core.js';
  import InventoryLink from './InventoryLink.svelte';

  let { context, endpoint, selection, remember } = $props();
  const platforms = { '': 'Both platforms', og: 'Open Graph', twitter: 'X / Twitter' };
  const problems = { '': 'All tags', missing: 'Missing or empty', conflict: 'Conflicting values',
    duplicate: 'Repeated tags', fallback: 'Fallback to Open Graph', relative: 'Relative URLs', invalid: 'Invalid tags or URLs', unmeasured: 'Not measured' };
  const limit = 25;
  let platform = $state('');
  let problem = $state('');
  let panel;
  let status = $state('');
  let data = $state.raw(null);
  let offset = $state(0);
  let end = $derived(offset + (data?.rows.length ?? 0));
  let csv = $state('');
  let request, results;
  let previewing = $state(null);

  onDestroy(() => request?.abort());

  export function snapshot() { return { open: panel.open, platform, problem }; }

  export function restore(saved) {
    platform = Object.hasOwn(platforms, saved.platform) ? saved.platform : '';
    problem = Object.hasOwn(problems, saved.problem) ? saved.problem : '';
    panel.open = !!saved.open;
  }

  async function preview(button, url) {
    const { signal } = request;
    previewing = url;
    try {
      const [{ socialPreview }, detail] = await Promise.all([
        import('../../../workbench/social.js'),
        api(endpoint + '?' + new URLSearchParams({ view: 'detail', url, limit: 1 }), { signal }),
      ]);
      if (!button.isConnected || !panel.open || signal.aborted) return;
      previewing = null;
      await tick();
      if (signal.aborted) return;
      button.focus({ preventScroll: true });
      const captures = context.result.coverage?.privateCaptures && context.base.startsWith('/api/audits/') && context.base + '/captures';
      socialPreview(results, detail, platform, captures);
    } catch (error) {
      if (!signal.aborted) status = error.message;
    } finally { if (!signal.aborted) previewing = null; }
  }

  export async function refresh(start = 0) {
    request?.abort();
    if (!panel.open) return;
    request = new AbortController();
    const { signal } = request;
    const query = new URLSearchParams(selection());
    query.set('view', 'social');
    if (platform) query.set('platform', platform);
    if (problem) query.set('problem', problem);
    status = t('Reading recorded tags…');
    data = previewing = null;
    try {
      const result = await api(endpoint + '?' + query + '&limit=' + limit + '&offset=' + start, { signal });
      if (signal.aborted) return;
      offset = start;
      data = result;
      status = data.total ? t('Showing {range} of {total} matching URLs', { range: isolateLtr((offset + 1) + '–' + end), total: data.total.toLocaleString(language) }) :
        t('No URLs match these filters. Try another tag status or platform.');
      query.set('export', 'csv');
      csv = endpoint + '?' + query;
    } catch (error) { if (!signal.aborted) status = error.message; }
  }

  async function change() {
    await tick();
    remember();
    refresh();
  }
</script>

<details class="investigation-disclosure" id="social-tags" bind:this={panel} ontoggle={change}>
  <summary><span>{t('Social meta tags')}</span><Icon name="chevronDown" size={15}/></summary>
  <div class="investigation-disclosure-body">
    <div class="investigation-stack">
      <div class="investigation-filter-fields">
        <div class="field investigation-field">
          <label for="social-platform">{t('Platform')}</label>
          <select id="social-platform" bind:value={platform} onchange={change}>
            {#each Object.entries(platforms) as [value, label]}<option {value}>{t(label)}</option>{/each}
          </select>
        </div>
        <div class="field investigation-field">
          <label for="social-problem">{t('Tag status')}</label>
          <select id="social-problem" bind:value={problem} onchange={change}>
            {#each Object.entries(problems) as [value, label]}<option {value}>{t(label)}</option>{/each}
          </select>
        </div>
      </div>
      <p class="muted">{t('Recorded page tags only. X can use Open Graph when a tag is absent. Previews only use images saved in this crawl.')}</p>
      <p role="status" class="muted">{status}</p>
      <div class="social-results" bind:this={results}>
        {#if data?.total}
          <DataTable label={t('Social meta tags')} headers={data.columns}>
            {#each data.rows as [url, ...values]}
              <tr>
                <td><div class="stack">
                  <InventoryLink {url}/>
                  <button type="button" aria-haspopup="dialog" disabled={previewing === url} onclick={event => preview(event.currentTarget, url)}>{t('Preview & edit')}</button>
                </div></td>
                {#each values as value}<td><bdi>{value}</bdi></td>{/each}
              </tr>
            {/each}
          </DataTable>
          <div class="investigation-filter-actions">
            <button type="button" disabled={!offset} onclick={() => refresh(offset - limit)}>{t('Previous URLs')}</button>
            <button type="button" disabled={end >= data.total} onclick={() => refresh(end)}>{t('Next URLs')}</button>
            <a class="investigation-download" href={csv}>{t('Download all matching tags CSV')}</a>
          </div>
        {/if}
      </div>
    </div>
  </div>
</details>
