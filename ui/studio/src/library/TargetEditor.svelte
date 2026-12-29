<script>
  import { safeAddress } from '../../../workbench/core.js';
  import { projectNotes, matchTarget } from '../../../workbench/tools.js';
  import { t } from '../../../workbench/locale.js';

  let { row, context } = $props();
  const url = $derived(safeAddress(row.url) ? new URL(row.url) : null);
  const domain = $derived(context?.audit?.domain || new URL(context?.result?.url || row.url).hostname);
  const path = $derived.by(() => {
    try { return decodeURIComponent(url.pathname); }
    catch { return url.pathname; }
  });
  let status = $state('');
  let phrase = $state('');
  let loaded = $state(false);
  let loading = $state(false);
  const notes = $derived(projectNotes(domain, url.href, value => status = value));

  async function load(event) {
    if (!event.currentTarget.open || loading || loaded) return;
    loading = true;
    status = 'Loading target…';
    try {
      phrase = await notes.read() || '';
      loaded = true;
      status = '';
    } catch (error) { status = error.message; }
    finally { loading = false; }
  }
</script>
{#if url}
  <details class="investigation-disclosure" ontoggle={load}>
    <summary>{t('Target phrase')}</summary>
    <p>{t('Editorial guidance only. Exact repetition is optional.')}</p>
    <fieldset class="stack" disabled={!loaded}>
      <label class="field">{t('Target for this URL')}<input maxlength="180" dir="auto" autocomplete="off" bind:value={phrase} oninput={() => notes.changed()} /></label>
      <div class="row">
        <button type="button" onclick={() => notes.save(phrase.trim())}>{t('Save target')}</button>
        <button type="button" onclick={() => { phrase = ''; notes.save(''); }}>{t('Remove')}</button>
      </div>
    </fieldset>
    <span role="status">{status}</span>
    <div class="stack" aria-live="polite">
      {#if phrase.trim()}
        {#each [[t('Title'),row.title],[t('Meta description'),row.metaDescription],['H1',row.h1],['Path',path]] as [label, value]}
          <p><strong>{label} · {label === 'Path' && path === '/' ? 'Homepage without a slug' : t(matchTarget(value,phrase))}</strong> <bdi>{value || '—'}</bdi></p>
        {/each}
      {/if}
    </div>
  </details>
{/if}
