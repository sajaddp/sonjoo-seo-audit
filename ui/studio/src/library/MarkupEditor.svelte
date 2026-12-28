<script>
  import { t } from '../../../workbench/locale.js';
  import { api } from '../../../workbench/core.js';
  import { schemaDraft, scriptBlock, download } from '../../../workbench/tools.js';
  import CopyButton from './CopyButton.svelte';

  let { row, evidence } = $props();
  let kind = $state('Article');
  const authors = $derived(evidence?.authors || []);
  const types = $derived(evidence?.structuredData?.types || []);
  let text = $derived(JSON.stringify(schemaDraft(kind, row, authors), null, 2));
  let response = $state.raw(null);
  let error = $state('');
  let serial = 0;

  function reset() {
    serial++;
    response = null;
    error = '';
  }

  async function validate() {
    reset();
    const token = serial;
    const draft = text;
    try {
      const value = JSON.parse(draft);
      if (value?.['@type'] !== kind) throw Error('Match @type to the selected template.');
      const data = await api('/api/markup', {method:'POST', headers:{'Content-Type':'application/json'}, body:draft});
      if (token === serial && draft === text) response = { ...data, script: scriptBlock(value) };
    } catch (failure) {
      if (token === serial && draft === text) error = 'Cannot validate · ' + failure.message;
    }
  }
</script>

<div class="stack">
  <label class="field">{t('Template · changing resets the draft')}
    <select bind:value={kind} onchange={reset}>
      {#each ['Article','Product','Organization','LocalBusiness','Event','BreadcrumbList'] as item}<option>{item}</option>{/each}
    </select>
  </label>
  <p>{t('Suggestions use the recorded URL, H1 or title and meta description. Confirm facts before publishing. Field checks do not guarantee rich results.')}</p>
  {#each authors as author}<p>{author.source} · {author.name}</p>{/each}
  {#if new Set(authors.map(a => a.name)).size > 1}<strong>{t('Conflicting authors. Choose the correct author.')}</strong>{/if}
  {#if types.length}<strong>{t('Existing entities ·')} {types.join(', ')}{t('. Check for conflicts before adding a second entity.')}</strong>{/if}
  <label class="field">{t('Edit JSON-LD')}<textarea rows="12" spellcheck="false" maxlength="32768" bind:value={text} oninput={reset}></textarea></label>
  <button type="button" onclick={validate}>{t('Validate and preview')}</button>
  <div role="status">
    {#if error}{error}
    {:else if response}
      <p>{t('Missing required fields ·')} {response.missing.join(', ') || 'None'}</p>
      <p>{t('Recommended ·')} {response.recommended.join(', ') || 'None'}</p>
      <textarea readonly rows="10" aria-label={t('Script preview')} value={response.script}></textarea>
      <div class="row">
        <CopyButton text={response.script} />
        <button type="button" onclick={() => download('schema.html', response.script)}>{t('Download script')}</button>
      </div>
    {/if}
  </div>
</div>
