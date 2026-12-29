<script>
  import { t } from '../../../workbench/locale.js';
  import { download, keywordGaps } from '../../../workbench/tools.js';
  import Organic from './Organic.svelte';

  const sample = {query:'seo',domain:'example.org',date:'2026-01-01',location:'US',language:'en',device:'mobile',engine:'Google',range:20,state:'outside',complete:true};
  const example = [sample, { ...sample, domain: 'example.net', state: 'ranked', position: 3, url: 'https://example.net/seo' }];
  let reference = $state('');
  let domains = $state('');
  let query = $state('');
  let only = $state(true);
  let rows, file;
  let message = $state('');
  let matches = $state.raw(null);
  const own = $derived(reference.trim().toLowerCase());

  function reset() { matches = null; message = ''; }
  function show() {
    reset();
    try {
      if (!rows) throw Error('Select a JSON file first.');
      const others = [...new Set(domains.toLowerCase().split(',').map(d=>d.trim()).filter(d=>d&&d!==own))];
      if (!own || !others.length || others.length>10) throw Error('Choose a reference and 1–10 other domains.');
      matches = keywordGaps(rows,own,others).filter(r=>(!only||r.reason==='Confirmed gap')&&r.query.toLowerCase().includes(query.toLowerCase()));
    } catch (e) { message = t(e.message); }
  }
  async function read() {
    reset();
    rows = undefined;
    message = t('Reading observations…');
    const input = file.files[0];
    try {
      if (!input || input.size > 4*1024*1024) throw Error();
      const parsed = JSON.parse(await input.text());
      if (input !== file.files[0]) return;
      rows = parsed;
      show();
    } catch {
      if (input === file.files[0]) message = t('Select a valid JSON file up to 4 MiB.');
    }
  }
</script>

<Organic/>
<div class="campaign-fields">
  <label class="field">{t('Reference domain')}<input dir="ltr" placeholder="example.org" bind:value={reference} oninput={reset}/></label>
  <label class="field">{t('Competitors (comma separated)')}<input dir="ltr" placeholder="example.net, example.com" bind:value={domains} oninput={reset}/></label>
</div>
<label class="field">{t('Ranking observations')}<input type="file" accept=".json" bind:this={file} onchange={read}/></label>
<p class="muted">{t('Use a local JSON file with up to 10,000 rows (4 MiB). Sonjoo does not fetch rankings.')}</p>
<details>
  <summary>{t('Example JSON')}</summary>
  <p>{t('In this example, example.net ranks third for “seo” and example.org is outside the top 20.')}</p>
  <pre dir="ltr">{JSON.stringify(example,null,2)}</pre>
</details>
<label class="field">{t('Query contains')}<input dir="auto" placeholder={t('Search queries')} bind:value={query} oninput={reset}/></label>
<div class="row">
  <label><input type="checkbox" bind:checked={only} oninput={reset}/> {t('Confirmed gaps only')}</label>
  <button class="primary" onclick={show}>{t('Compare')}</button>
</div>
<div class="stack" aria-live="polite">
  {message}
  {#if matches}
    <p>{t('Showing {shown} of {total} comparisons. Export includes all matches.', {shown: Math.min(100,matches.length), total: matches.length})}</p>
    <button onclick={() => download('keyword-gaps.json', JSON.stringify(matches), 'application/json')}>{t('Export results')}</button>
    {#each matches.slice(0,100) as r}
      <p><strong>{r.query} · {t(r.reason)}</strong><br/>
        {[r.engine,r.device,r.location,r.language,r.date,'Top '+r.range].join(' · ')}<br/>
        {[own,r.referencePosition ?? '—',r.referenceUrl, r.domain,r.position ?? '—',r.url].join(' · ')}</p>
    {/each}
  {/if}
</div>
