<script>
  import Icon from '../Icon.svelte';
  import { tick } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { api } from '../../../workbench/core.js';
  import { download } from '../../../workbench/tools.js';
  import { redirectRules } from '../../../workbench/redirects.js';
  import DataTable from './DataTable.svelte';

  let { endpoint, selection, address } = $props();
  let panel;
  export function close() { panel.open = false; }
  const origin = $derived(new URL(address || location.origin).origin);
  let input = $state();
  let mappings = $state('');
  let format = $state('Apache');
  let code = $state('');
  let consent = $state(false);
  let rules = $state('');
  let error = $state('');
  let page = $state.raw(null);

  function clear() { rules = error = ''; }

  function preview() {
    clear();
    try { rules = redirectRules(mappings, origin, format, Number(code), consent); }
    catch (reason) { error = reason.message; }
  }

  async function add(url, final) {
    mappings += (mappings ? '\n' : '') + url + ' ' + final;
    clear();
    await tick();
    input.focus();
  }

  async function pairs(offset) {
    const query = new URLSearchParams(selection());
    query.set('view', 'redirects');
    query.set('offset', offset);
    query.set('limit', 50);
    const data = await api(endpoint + '?' + query);
    query.delete('offset');
    query.delete('limit');
    query.set('export', 'csv');
    return { data, offset, counts: data.coverage.redirects, href: endpoint + '?' + query };
  }
</script>

<details bind:this={panel} class="investigation-disclosure" ontoggle={event => { if (event.currentTarget.open) page = pairs(0); }}>
  <summary><span>{t('Redirecting links and rules')}</span><Icon name="chevronDown" size={15}/></summary>
  <div class="stack investigation-disclosure-body">
    <div class="stack">
      {#if page}
        {#await page}
          {t('Reading observed links…')}
        {:then result}
          {const { data, counts, offset } = $derived(result)}
          <p>{counts.referrers} {t('referring pages ·')} {counts.targets} {t('redirecting destinations ·')} {counts.checked} {t('checked pairs ·')} {counts.excluded} {t('excluded ·')} {counts.unresolved} {t('unresolved. Update links on referring pages directly where possible.')}</p>
          <a href={result.href}>{t('Export redirect pairs')}</a>
          <DataTable label="Redirecting links" columns={[...data.columns, 'Migration']}>
            {#each data.rows as [from, url, initial, final, last, hops]}
              <tr>
                <td>{from ?? '—'}</td><td>{url ?? '—'}</td><td>{initial ?? '—'}</td>
                <td>{final ?? t('Partial')}</td><td>{last ?? '—'}</td>
                <td><details><summary>{t('Hops')}</summary><pre>{hops}</pre></details></td>
                <td>
                  {#if final && last >= 200 && last < 300 && URL.parse(url)?.origin === origin}
                    <button type="button" onclick={() => add(url, final)}>{t('Add mapping')}</button>
                  {:else}{t('Review manually')}{/if}
                </td>
              </tr>
            {/each}
          </DataTable>
          {#if offset > 0}<button type="button" onclick={() => page = pairs(offset - 50)}>{t('Previous pairs')}</button>{/if}
          {#if offset + 50 < data.total}<button type="button" onclick={() => page = pairs(offset + 50)}>{t('More pairs')}</button>{/if}
        {:catch reason}
          <p role="alert">{reason.message}</p>
        {/await}
      {/if}
    </div>
    <div class="stack" oninput={clear}>
      <label class="field">{t('Reviewed mappings · one source and destination per line')}
        <textarea bind:this={input} bind:value={mappings} rows="5" maxlength="100000" placeholder="https://site.test/old https://site.test/new"></textarea>
      </label>
      <div class="row">
        <label class="field">{t('Server')}
          <select bind:value={format}>
            {#each ['Apache', 'Nginx', 'Next.js', 'Vercel'] as value}<option {value}>{value}</option>{/each}
          </select>
        </label>
        <label class="field">{t('Response')}
          <select bind:value={code}>
            <option value="">{t('Choose status')}</option>
            {#each [301, 302, 307, 308] as value}
              <option value={String(value)}>{value} · {[301, 308].includes(value) ? 'permanent' : 'temporary'}</option>
            {/each}
          </select>
        </label>
        <label><input type="checkbox" bind:checked={consent}/> {t('Allow destination origin changes')}</label>
      </div>
      <p>{t('Plain paths only. Apply to')} {origin} {t('only. 307 and 308 preserve the method. 301 and 302 may convert POST to GET. Next.js output is the redirects array. Test trailing slash and query behavior before deploying.')}</p>
      <button type="button" onclick={preview}>{t('Preview rules')}</button>
      <div role="status">
        {#if error}{error}
        {:else if rules}
          <pre>{rules}</pre>
          <button type="button" onclick={() => download('redirects.txt', rules)}>{t('Download rules')}</button>
        {/if}
      </div>
    </div>
  </div>
</details>
