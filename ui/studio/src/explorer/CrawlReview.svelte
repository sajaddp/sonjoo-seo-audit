<script>
  import { isolateLtr, t } from '../../../workbench/locale.js';
  import { providers, presets, setupRequest } from './providers.js';

  let { hidden = false } = $props();
  let open = $state(false);
  let enabled = $state(false);
  let pending = $state(false);
  let connection = $state.raw(null);
  let name = $derived(connection?.model && providers[connection.provider]?.[0]);
  let metered = $derived(!!connection?.ratePerMillion);
  let error = $state('');
  let path = $state('/');
  let questions = $state(t(presets[0][1]));
  let requests = $state(20);
  let tokens = $state(100000);
  let cents = $state(50);
  let approved = $state(false);
  let permission;

  async function load() {
    if (pending) return;
    approved = false;
    pending = true;
    error = '';
    try {
      connection = await setupRequest('prompt-status');
    } catch (failure) {
      error = failure.message;
      connection = null;
    } finally {
      if (!name) enabled = false;
      pending = false;
    }
  }

  export function approve() { return permission; }
  export function invalidate() { approved = false; }

  export function showSummary() {
    if (hidden || !enabled || !name) return '';
    return [isolateLtr(name + ' · ' + connection.model), isolateLtr(path),
      t('{count} requests', { count: requests ?? '' }), t('{count} tokens', { count: tokens ?? '' }),
      metered && isolateLtr('$' + ((cents ?? 0) / 100).toFixed(2)), t(approved ? 'Authorized' : 'Approval required')].filter(Boolean).join(' · ');
  }

  export function input(url) {
    if (hidden || !enabled) return;
    const valid = (value, max) => Number.isInteger(value) && value >= 1 && value <= max;
    if (pending || !name || !approved || !path.startsWith('/') || !questions.trim() ||
        !valid(requests, 100) || !valid(tokens, 1000000) || (metered && !valid(cents, 10000))) {
      open = true;
      throw new Error(t('Check the AI connection, questions, path and limits. Authorize this run or turn off review.'));
    }
    const { provider, model, connectionId, ratePerMillion } = connection;
    approved = false;
    return { connectionId, path, authorized: true, plan: { audit: url, provider, model,
      questions: questions.split('\n').map(q => q.trim()).filter(Boolean), requestLimit: requests,
      tokenLimit: tokens, ratePerMillion, costCents: metered ? cents : 0 } };
  }
</script>

<details class="run-disclosure" {hidden} bind:open ontoggle={event => { if (event.currentTarget.open && !name) load(); }}>
  <summary>{t('Review matching pages with AI')}</summary>
  <div class="run-disclosure-body stack" oninput={event => { if (event.target !== permission) invalidate(); }}>
    <div class="row">
      <p role="status">
        {#if pending}{t('Loading…')}
        {:else if name}<bdi dir="ltr">{name} · {connection.model}{metered ? ' · $' + connection.ratePerMillion + ' ' + t('per million tokens') : ''}</bdi>
        {:else}{error || t('Connect a model in Settings, then refresh.')}{/if}
      </p>
      <a href="/settings#ai" target="_blank" rel="noopener">{t('Set up AI')}</a>
      <button class="button lib-small-button" type="button" disabled={pending} onclick={load}>{t('Refresh connection')}</button>
    </div>
    <label><input type="checkbox" bind:checked={enabled} disabled={!name || pending}/> {t('Review text from this crawl')}</label>
    <div class="stack" hidden={!enabled}>
      <label class="field">{t('URL path starts with')}<input bind:value={path} maxlength="256" dir="ltr"/></label>
      <label class="field">{t('Questions (one per line, up to four)')}<textarea rows="3" maxlength="1024" dir="auto" bind:value={questions}></textarea></label>
      <div class="run-crawl-fields">
        <label class="field">{t('Request limit')}<input type="number" bind:value={requests} required min="1" max="100" disabled={hidden || !enabled}/></label>
        <label class="field">{t('Token budget')}<input type="number" bind:value={tokens} required min="1" max="1000000" disabled={hidden || !enabled}/></label>
        <label class="field" hidden={!metered}>{t('Maximum cost (US cents)')}<input type="number" bind:value={cents} required min="1" max="10000" disabled={hidden || !enabled || !metered}/></label>
      </div>
      <small class="run-hint">{t('One request per unique sample as new pages arrive. Limits are estimates. Cancel from Activity or the report. Review results last until disconnect, restart or the next review.')}</small>
      <label><input type="checkbox" bind:this={permission} bind:checked={approved} disabled={pending}/>
        <span>{t('For this crawl only, allow {provider} to process my questions and up to 4,096 bytes of visible text per matching page. No URL field or HTML.', { provider: name })}</span>
      </label>
    </div>
  </div>
</details>
