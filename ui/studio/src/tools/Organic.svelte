<script>
  import { api } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { topicGaps, download } from '../../../workbench/tools.js';
  const lang = code => new Intl.Locale(code).language;
  const insufficient = 'Insufficient evidence. Include the target and two comparable sites.';
  let pages = $state([]);
  let context = $state('');
  let status = $state('');
  let busy = $state(false);
  let topics = $state.raw(null);
  let file;
  let search = $state.raw(null);

  const example = { query: 'bike care', engine: 'Google', date: '2026-01-01', device: 'mobile', location: 'US',
    language: 'en', intent: 'guide', target: { url: 'https://example.org/care' },
    results: [{ position: 1, url: 'https://example.net/bikes', intent: 'guide' },
      { position: 2, url: 'https://example.com/bikes', intent: 'guide' }] };

  function reset() {
    status = '';
    topics = null;
    for (const page of pages) page.state = page.reason;
  }

  async function read() {
    reset();
    pages = [];
    const input = file.files[0];
    if (!input) return;
    try {
      if (input.size > 4 * 1024 * 1024) throw Error('Choose a JSON file up to 4 MiB.');
      const data = JSON.parse(await input.text());
      if (input !== file.files[0]) return;
      const { target, results, query, engine, date, location, device, language, intent } = data;
      if (![query, engine, date, location, device, language, intent].every(v => typeof v === 'string' && v.trim()) ||
          !/^\d{4}-\d{2}-\d{2}$/.test(date) || new Date(date).toISOString().slice(0, 10) !== date ||
          !Array.isArray(results) || !results.length || results.length > 20 ||
          results.some(r => !Number.isInteger(r.position) || r.position < 1)) throw Error('Check search context and 1–20 organic results.');
      const primary = lang(language);
      const candidates = [target, ...results.sort((a,b) => a.position - b.position)].map((r, i) => {
        const url = new URL(r.url);
        if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) throw Error('Use public HTTP(S) URLs without credentials.');
        url.hash = '';
        const reason = (r.language && lang(r.language) !== primary) ? 'Different language' :
          (i || r.intent) && r.intent !== intent ? 'Different or missing intent' : '';
        if ('html' in r && typeof r.html !== 'string') throw Error('Each html field must contain a string.');
        return { url: url.href, host: url.hostname.replace(/^www\.|\.+$/g, ''), position: r.position,
          html: r.html, imported: typeof r.html === 'string', reason, selected: !reason, state: reason };
      });
      context = [query, engine, date, location, device, language, intent].join(' · ');
      search = {query, language, primary};
      pages = candidates;
    } catch (error) { if (input === file.files[0]) status = error.message; }
  }

  async function run() {
    const { language, primary } = search;
    const words = new Intl.Segmenter(language, { granularity: 'word' });
    const approved = pages.filter(row => row.selected);
    if (!pages[0].selected || new Set(approved.map(row => row.host)).size < 3) {
      status = insufficient;
      return;
    }
    if (approved.some(row => !row.imported) && !confirm(t('Read robots.txt and HTML from the selected public URLs without captured HTML? No ranking service is used.'))) return;
    const domains = new Set(), texts = new Set(), samples = [];
    reset();
    busy = true;
    try {
      for (const row of pages) {
        if (!file?.isConnected) return;
        if (row !== pages[0] && !samples.length) break;
        row.state = row.reason || (!row.selected ? 'Excluded' : domains.has(row.host) ? 'Duplicate domain' : '');
        if (row.state) continue;
        if (!row.imported) domains.add(row.host);
        status = 'Reading ' + row.url;
        try {
          const page = await api('/api/measurements', { method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ action: 'organic-text', url: row.url, html: row.html, fetch: !row.imported }) });
          if (page.language && lang(page.language) !== primary) throw Error('Different language');
          const text = page.text.trim();
          const identity = text.replace(/\s+/gu, ' ').toLowerCase();
          if (texts.has(identity)) throw Error('Duplicate content');
          if (Array.from(words.segment(text), word => word.isWordLike).filter(Boolean).length < 10) throw Error('Insufficient text');
          texts.add(identity);
          domains.add(row.host);
          row.state = 'Included' + (page.limited ? ' · Sample limited' : '') + (!page.language ? ' · Language from import' : '');
          samples.push({ url: row.url, position: row.position, text });
        } catch (error) { row.state = error.message; }
      }
      if (samples.length < 3) {
        status = insufficient;
        return;
      }
      const stop = primary === 'en' ? new Set(await api('/workbench/stopwords.json')) : undefined;
      topics = topicGaps(samples[0], samples.slice(1), language, stop);
      status = (samples.length - 1) + ' comparable results · ' + topics.length + ' topics shown.';
    } catch (error) { status = error.message; } finally { busy = false; }
  }
</script>

<details>
  <summary>{t('Compare content with organic results')}</summary>
  <p>{t('Import one search. Review URLs before fetching. Include an html string for each page to work entirely offline.')}</p>
  <button onclick={() => download('organic.json', JSON.stringify(example,null,2))}>{t('Download example')}</button>
  <label class="field">{t('Organic results JSON')}<input type="file" accept=".json" bind:this={file} disabled={busy} onchange={read}/></label>
  {#if pages.length}
    <div class="stack">
      <strong>{context}</strong>
      {#each pages as page,i}
        <label><input type="checkbox" disabled={busy || !i || !!page.reason} bind:checked={page.selected} onchange={reset}/>
          {i ? ' #' + page.position : ' Target'} <bdi>{page.url}</bdi> · {page.imported ? 'Imported HTML' : 'Public fetch'} <span>{page.state}</span></label>
      {/each}
      <button onclick={run} disabled={busy}>{t('Compare selected pages')}</button>
    </div>
  {/if}
  <p role="status">{status}</p>
  {#if topics}
    <div class="stack">
      <p>{t('Mean competitor TF-IDF minus your page, using words and two-word phrases found on at least two sites. Review relevance before editing.')}</p>
      {#each topics as topic}
        <details>
          <summary>{topic.term} · {t('{count} sources', { count: topic.support })} · {t(topic.missing ? 'Absent' : 'Lower weight')} · +{topic.delta.toPrecision(3)}</summary>
          <p>{t('Would a reader searching for “{query}” need more about “{term}”?', { query: search.query, term: topic.term })}</p>
          {#each topic.sources as r}<p>#{r.position} <bdi>{r.url}</bdi><br/><bdi>{r.excerpt}</bdi></p>{/each}
        </details>
      {/each}
    </div>
  {/if}
</details>
