<script>
  import { onDestroy } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import { api } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { accountName, lmHelp, planHelp, presets, providerLabel, providers, setupRequest } from './providers.js';
  import ReviewOutput from './ReviewOutput.svelte';

  let { endpoint, selection } = $props();
  const maxPages = 10;
  const selected = new SvelteMap();
  let active = $state.raw(null);
  let blocked = $state(false);
  let pending = $state('');
  let enabled = $state(false);
  let manual = $state(false);
  let connection = $state.raw(null);
  let provider = $state('ollama');
  let model = $state('');
  let source = $state('body');
  let name = $state('');
  let samples = $state.raw([]);
  let offset = $state(0);
  let total = $state(0);
  let questions = $state(presets.map(([, question]) => t(question)));
  let requests = $state(3);
  let tokens = $state(25000);
  let cents = $state(25);
  let rate = $state();
  let consent = $state(false);
  let status = $state('');
  let noSamples = $state(false);
  let result = $state.raw(null);
  let extraction, authorization;
  let plan = $derived(provider === 'chatgpt');
  let metered = $derived(Boolean(providers[provider][2]));
  let external = $derived(plan || metered);
  let destination = $derived(connection?.chatgpt ? accountName(connection.chatgpt.index) : providers[provider][0]);
  let overLimit = $derived(selected.size > requests);
  let unavailable = $derived(!!active || blocked || !selected.size || overLimit || !model.trim());
  let cannotSubmit = $derived(unavailable || (external && !consent));

  onDestroy(() => active?.abort());

  function begin(action) {
    active?.abort();
    consent = false;
    noSamples = false;
    pending = action;
    status = action === 'review' ? t('Reviewing selected pages…') : t('Loading…');
    active = new AbortController();
    return active;
  }

  function finish() {
    active = null;
    pending = '';
  }

  async function connect() {
    const task = begin('connect');
    let session;
    try {
      session = await setupRequest('prompt-status', {}, task.signal);
      if (active !== task) return;
      status = '';
    } catch (error) {
      if (active !== task) return;
      status = error.message;
    }
    finish();
    connection = session?.model ? session : null;
    manual = false;
    provider = connection?.provider ?? 'ollama';
    model = connection?.model ?? '';
    rate = connection?.ratePerMillion || undefined;
    if (connection && enabled && !samples.length) preview(0);
  }

  function clearSelection() {
    selected.clear();
    consent = false;
  }

  export function setBlocked(value) { blocked = value; }

  export function reset() {
    active?.abort();
    finish();
    samples = [];
    total = offset = 0;
    clearSelection();
    if (!enabled) result = null;
    status = '';
    noSamples = false;
  }

  export function reorder() {
    if (enabled && !['connect', 'review'].includes(pending) && (active || samples.length)) preview(0);
  }

  async function preview(page) {
    if (source === 'extract' && !name.trim()) {
      status = t('Enter an extraction name.');
      extraction.focus();
      return;
    }
    const task = begin('preview');
    const query = new URLSearchParams(selection());
    query.set('promptSource', source === 'body' ? 'body' : 'extract:' + name.trim());
    query.set('limit', maxPages);
    query.set('offset', page);
    try {
      const data = await api(endpoint + '?' + query, { signal: task.signal });
      if (active !== task) return;
      samples = data.rows;
      offset = page;
      total = data.total;
      status = samples.length ? '' : t('No matching pages');
      noSamples = samples.length && !samples.some(row => row.text.trim());
      for (const row of samples) {
        const saved = selected.get(row.url);
        if (saved && saved.text !== row.text) selected.delete(row.url);
      }
    } catch (error) {
      if (active === task) status = error.message;
    } finally {
      if (active === task) finish();
    }
  }

  function choose(check, row) {
    if (!check.checked) selected.delete(row.url);
    else if (selected.size < maxPages) selected.set(row.url, row);
    else check.checked = false;
    consent = false;
  }

  async function submit(event) {
    event.preventDefault();
    if (!enabled || cannotSubmit) return;
    const review = {
      audit: endpoint, provider, model: model.trim(), questions: questions.map(q => q.trim()).filter(Boolean),
      requestLimit: requests, tokenLimit: tokens, ratePerMillion: metered ? rate : 0, costCents: metered ? cents : 0,
    };
    const task = begin('review');
    try {
      const data = await setupRequest('prompt', {
        connectionId: connection?.connectionId, enabled: true, plan: review, pages: [...selected.values()],
        consent: external ? provider + '/' + review.model : null,
      }, task.signal);
      if (active !== task || task.signal.aborted) return;
      result = data;
      const unassessed = data.results.some(page => page.observations.some(row => row.state === 'unassessed'));
      status = data.results.at(-1)?.error ? t('Review stopped. Check the last result.')
        : unassessed ? t('Some answers could not be assessed. Review the results below.') : t('Review complete.');
    } catch (error) {
      if (active === task) status = error.message;
    } finally {
      if (active === task) {
        if (task.signal.aborted) status = t('Review cancelled.');
        finish();
      }
    }
  }
</script>

<form class="stack prompt-review" onsubmit={submit}>
  <p>{t('Select pages and ask the same questions about each one. Check the quotes against the saved text. Scores stay unchanged. Download results before leaving.')}</p>
  <div class="row">
    <label><input type="checkbox" checked={enabled} onchange={event => {
      enabled = event.currentTarget.checked;
      reset();
      if (enabled) connect();
    }}/> {t('Enable AI review for this report')}</label>
    <a href="/settings#ai" target="_blank" rel="noopener" hidden={enabled}>{t('Set up AI')}</a>
  </div>
  <fieldset class="stack" hidden={!enabled} disabled={!enabled || pending === 'connect' || pending === 'review'} inert={blocked}
    oninput={event => { if (event.target !== authorization) consent = false; }}>
    <div class="row">
      <strong>{#if model.trim()}<bdi dir="ltr">{destination} / {model.trim()}</bdi>{:else}{t('Choose a model in Settings, then refresh the connection here.')}{/if}</strong>
      <a href="/settings#ai" target="_blank" rel="noopener">{t(connection ? 'Settings' : 'Set up AI')}</a>
      <button type="button" class="inline-action" onclick={connect}>{t('Refresh connection')}</button>
    </div>
    <details bind:open={manual} hidden={!!connection}>
      <summary>{t('Manual model setup')}</summary>
      <div class="investigation-filter-fields">
        <label class="field">{t('Provider')}
          <select bind:value={provider}>
            {#each Object.keys(providers) as value}<option {value} hidden={value === 'chatgpt'}>{providerLabel(value)}</option>{/each}
          </select>
        </label>
        <label class="field">{t('Model')}
          <input required dir="ltr" bind:value={model} maxlength={provider === 'lmstudio' ? 256 : 100} placeholder={provider === 'ollama' ? 'llama3.2' : ''}/>
        </label>
      </div>
      <p class="muted">
        {#if provider === 'lmstudio'}{t(lmHelp)}
        {:else if !external}{t('Use an installed local model. Ollama must be running on port 11434 with cloud features disabled.')}
        {:else}{t('Before starting Sonjoo, set')} <code>SONJOO_{provider.toUpperCase()}_API_KEY</code>{/if}
      </p>
    </details>
    <div class="investigation-filter-fields">
      <label class="field">{t('Input source')}
        <select bind:value={source} onchange={reset}>
          <option value="body">{t('Visible body sample')}</option>
          <option value="extract">{t('Custom extraction')}</option>
        </select>
      </label>
      <label class="field" hidden={source !== 'extract'}>{t('Extraction name')}
        <input bind:this={extraction} bind:value={name} oninput={reset} maxlength="128" dir="auto"/>
      </label>
      <button type="button" onclick={() => preview(0)}>{t('Preview filtered pages')}</button>
    </div>
    <div class="row">
      <strong aria-live="polite">{t('Selected pages: {count}', { count: selected.size })}</strong>
      <button type="button" class="inline-action" disabled={!selected.size} onclick={clearSelection}>{t('Clear selection')}</button>
      <span class="muted" aria-live="polite">
        {#if overLimit}{t('Request limit: {limit}. Change it under “{settings}”.', { limit: requests, settings: t('Request and token limits') })}
        {:else if selected.size === maxPages}{t('Maximum 10 pages per review.')}{/if}
      </span>
    </div>
    <div class="prompt-samples">
      {#each samples as row (row.url)}
        <div>
          <label><input type="checkbox" disabled={!row.text.trim()} checked={selected.has(row.url)} onchange={event => choose(event.currentTarget, row)}/> <bdi dir="ltr">{row.url}</bdi></label>
          {#if row.text.trim()}
            <details>
              <summary>{t('Inspect sample')}{row.limited ? t(' · Truncated sample') : ''}</summary>
              <p dir="auto">{row.text}</p>
            </details>
          {:else}
            <small>{t('No captured value')}</small>
          {/if}
        </div>
      {/each}
    </div>
    {#if total > maxPages}
      <div class="row">
        <button type="button" disabled={!offset} onclick={() => preview(offset - maxPages)}>{t('Previous')}</button>
        <span dir="ltr">{offset + 1}–{offset + samples.length} / {total}</span>
        <button type="button" disabled={offset + maxPages >= total} onclick={() => preview(offset + maxPages)}>{t('Next')}</button>
      </div>
    {/if}
    <details>
      <summary>{t('Questions · preset v1')}</summary>
      <p class="muted">{t('Edit any question or clear it to skip it. The model receives only these questions and each selected sample.')}</p>
      <div class="prompt-questions">
        {#each presets as [label], i}
          <label class="field">{t(label)}<textarea rows="2" maxlength="256" dir="auto" bind:value={questions[i]}></textarea></label>
        {/each}
      </div>
    </details>
    <details>
      <summary>{t('Request and token limits')}</summary>
      <div class="investigation-filter-fields">
        <label class="field">{t('Request limit')}<input type="number" required min="1" max={maxPages} bind:value={requests}/></label>
        <label class="field">{t('Token budget')}<input type="number" required min="1" max="100000" bind:value={tokens}/></label>
      </div>
    </details>
    <fieldset class="stack" disabled={!external} hidden={!external}>
      <legend>{t('External processing')}</legend>
      <p class="muted" hidden={!!connection}>{t('Enter the higher input or output price, rounded up. This is a spending estimate, not a billing guarantee.')}</p>
      <div class="investigation-filter-fields" hidden={!metered}>
        <label class="field" hidden={!!connection}>{t('USD per million tokens')}
          <input type="number" bind:value={rate} readonly={!!connection} required disabled={!metered} min="1" max="100000"/>
        </label>
        <label class="field">{t('Maximum cost (US cents)')}<input type="number" required min="1" max="10000" disabled={!metered} bind:value={cents}/></label>
      </div>
      {#if plan}
        <p>{t(planHelp)} <a href="https://chatgpt.com/settings/usage" target="_blank" rel="noopener noreferrer">{t('Manage ChatGPT usage')}</a></p>
      {/if}
      <label><input type="checkbox" bind:this={authorization} required disabled={unavailable} bind:checked={consent}/>
        <span>{t('I authorize sending the selected samples and questions to')} <bdi dir="ltr">{plan ? destination : providerLabel(provider)} / {model.trim()} ({selected.size})</bdi>.</span>
      </label>
    </fieldset>
    <div class="row"><button type="submit" class="button primary" disabled={cannotSubmit}>{t('Review selected pages')}</button></div>
  </fieldset>
  <p role="status">{status}
    {#if noSamples}
      {t('No samples available. Save text for content analysis or configure a matching extraction before crawling.')} <a href="/run?mode=crawl">{t('New audit')}</a>
    {/if}
  </p>
  {#if pending === 'review'}<button type="button" onclick={() => active?.abort()}>{t('Cancel')}</button>{/if}
  {#if result}<div><ReviewOutput data={result}/></div>{/if}
</form>
