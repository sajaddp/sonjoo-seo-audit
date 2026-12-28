<script>
  import { t } from '../../../workbench/locale.js';
  import { onDestroy, tick, untrack } from 'svelte';
  import { api } from '../../../workbench/core.js';
  import { methods, examples, extractionValue } from '../../../workbench/extraction-profile.js';
  import { extractionStatus } from '../../../workbench/extraction-results.js';

  let { site, network, rule, remove } = $props();
  let open = $state(false);
  let name, expression, attribute, group, maxMatches, target, sample, summary;
  let fields = $state(untrack(() => ({
    name: rule.name ?? '', method: rule.method ?? 'css', expression: rule.expression ?? rule.selector ?? '',
    source: rule.source ?? 'original', output: rule.output ?? (rule.attribute ? 'attribute' : 'text'), attribute: rule.attribute ?? '',
    group: rule.group ?? 0, multiple: Boolean(rule.multiple), max: rule.max_matches ?? 20,
  })));
  const outputs = [['text', 'Text'], ['attribute', 'Attribute'], ['html', 'HTML fragment'], ['json', 'JSON value']];
  const regex = $derived(fields.method === 'regex');
  const script = $derived(fields.method === 'javascript');
  const structured = $derived(fields.method === 'json' || fields.method === 'json-ld');
  const takesAttribute = $derived(!regex && fields.output === 'attribute');
  const pick = $derived(['css', 'xpath'].includes(fields.method));
  const inspectAll = $derived(!fields.multiple && pick);
  const origin = $derived(new URL(site).origin);
  let pending = $state.raw(null);
  let picker = $state.raw(null);
  let matches = $state.raw([]);
  let status = $state('');

  export function value() { return extractionValue(fields); }
  export function focusSummary() { summary.focus(); }
  export async function focus() {
    open = true;
    await tick();
    name.focus();
  }

  function disabled(output) { return output !== 'text' && (structured !== (output === 'json')); }
  function changeMethod(event) {
    fields.method = event.currentTarget.value;
    if (script || disabled(fields.output)) fields.output = 'text';
  }
  function clearTest() {
    pending?.abort();
    pending = null;
    picker = null;
    matches = [];
    status = '';
  }
  onDestroy(() => pending?.abort());

  async function choose(item) {
    const { remote, snapshot } = picker;
    fields.expression = item[fields.method];
    clearTest();
    await tick();
    expression.focus();
    runTest(remote, false, true, snapshot);
  }

  async function runTest(remote, picking = false, inspect = false, snapshot) {
    if (pending) return;
    for (const control of picking ? [] : inspect ? [expression, attribute] : [name, expression, attribute, group, maxMatches]) if (!control.reportValidity()) return;
    if (remote && !target.value.trim()) {
      status = 'Enter a page URL on this site.';
      target.focus();
      return;
    }
    if (!remote && !sample.value.trim()) {
      status = 'Paste sample HTML to test this rule.';
      sample.focus();
      return;
    }
    clearTest();
    const request = new AbortController();
    pending = request;
    status = 'Testing extraction rule…';
    try {
      const input = snapshot ? { snapshot } : remote
        ? { url: target.value.trim(), site: origin, networkProfile: network.trim() || undefined }
        : { html: sample.value };
      const result = await api('/api/extraction/preview', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ ...input, ...(picking && { picker: true }), rule: picking
          ? { name: 'Preview', source: fields.source, expression: 'body', method: 'css' }
          : inspect ? { ...value(), name: name.value.trim() || 'Preview', multiple: true, max_matches: 100 } : value() }), signal: request.signal,
      });
      if (pending !== request) return;
      if (picking) {
        const items = result.items ?? [];
        status = items.length
          ? 'Select an element in the text preview to test its expression.' + (result.limited ? ' Only the first elements are shown.' : '')
          : result.message || 'No visible text elements found.';
        picker = { items, remote, snapshot: result.snapshot };
        return;
      }
      matches = Array.isArray(result.values) ? result.values : [];
      status = [
        result.status === 'matched' ? `${matches.length} ${matches.length === 1 ? 'match' : 'matches'}` : extractionStatus(result.status),
        inspect && !fields.multiple && matches.length > 1 ? 'Only the first value will be saved unless you enable Keep multiple matches' : '',
        result.source === 'rendered' ? 'Rendered HTML' : 'Original HTML', result.message, result.truncated ? 'The result reached a size limit.' : '',
      ].filter(Boolean).join('. ');
    } catch (error) {
      if (pending === request) status = error.message;
    } finally {
      if (pending === request) {
        pending = undefined;
      }
    }
  }

</script>

<details class="run-disclosure profile-extraction-rule" bind:open oninput={clearTest}>
  <summary bind:this={summary}>
    <span class="profile-extraction-label">
      <span>{fields.name.trim() || 'New extraction rule'}</span>
      <small class="muted">{methods.find(([key]) => key === fields.method)?.[1]}</small>
    </span>
  </summary>
  <div class="run-disclosure-body profile-section">
    <div class="profile-grid">
      <label class="field profile-field"><span class="label">{t('Rule name')}</span>
        <input type="text" required maxlength="100" bind:this={name} bind:value={fields.name} /></label>
      <label class="field profile-field"><span class="label">{t('Match using')}</span>
        <select value={fields.method} onchange={changeMethod}>
          {#each methods as [key, label]}<option value={key}>{label}</option>{/each}
        </select>
      </label>
    </div>
    <label class="field profile-field"><span class="label">{t('Expression')}</span>
      <input type="text" required maxlength="1024" spellcheck="false" placeholder={examples[fields.method]}
        bind:this={expression} bind:value={fields.expression} />
    </label>
    {#if script}
      <p class="muted">{t('Runs in isolation on the html string. Return a string, an array of strings or null. Script text is recorded in reports. Never include secrets.')}</p>
    {:else if structured}
      <p class="muted">{t('Enter a JSON Pointer for {type} scripts. Use /* for each item in an array.', { type: fields.method === 'json-ld' ? 'application/ld+json' : 'application/json' })}</p>
    {/if}
    <details class="run-disclosure">
      <summary><span>{t('Advanced options')}</span></summary>
      <div class="run-disclosure-body profile-section">
        <div class="profile-grid">
          <label class="field profile-field"><span class="label">{t('HTML source')}</span>
            <select bind:value={fields.source}><option value="original">{t('Original HTML')}</option><option value="rendered">{t('Rendered HTML')}</option></select>
          </label>
          <label class="field profile-field" hidden={regex || script}><span class="label">{t('Extract')}</span>
            <select disabled={regex || script} bind:value={fields.output}>
              {#each outputs as [key, label]}<option value={key} disabled={disabled(key)}>{label}</option>{/each}
            </select>
          </label>
          <label class="field profile-field" hidden={!takesAttribute}><span class="label">{t('Attribute name')}</span>
            <input type="text" maxlength="128" spellcheck="false" required={takesAttribute} disabled={!takesAttribute}
              bind:this={attribute} bind:value={fields.attribute} />
          </label>
          <label class="field profile-field" hidden={!regex}><span class="label">{t('Capture group (0 for the full match)')}</span>
            <input type="number" min="0" step="1" disabled={!regex} bind:this={group} bind:value={fields.group} />
          </label>
        </div>
        <label class="run-toggle"><input type="checkbox" bind:checked={fields.multiple} /><strong>{t('Keep multiple matches')}</strong></label>
        <label class="field profile-field" hidden={!fields.multiple}><span class="label">{t('Maximum matches (2–100)')}</span>
          <input type="number" min="2" max="100" step="1" required disabled={!fields.multiple} bind:this={maxMatches} bind:value={fields.max} />
        </label>
        <p class="muted">{t('Rendered HTML is available when Chromium rendering is enabled and succeeds.')}</p>
      </div>
    </details>
    <details class="run-disclosure">
      <summary><span>{t('Test rule')}</span></summary>
      <div class="run-disclosure-body profile-section">
        <div class="profile-grid extraction-tests">
          <div class="stack">
            <label class="field profile-field"><span class="label">{t('Sample HTML')}</span>
              <textarea rows="4" maxlength={2 * 1024 * 1024} spellcheck="false" autocomplete="off"
                placeholder="<h1>Sample product</h1>" bind:this={sample}></textarea>
            </label>
            <p class="muted">{t('Paste the {source} HTML. The sample is used once for this test.', { source: t(fields.source === 'rendered' ? 'rendered' : 'original') })}</p>
            <button type="button" class="button" aria-disabled={pending ? true : undefined} onclick={() => runTest(false, false, inspectAll)}>{t('Run test')}</button>
            {#if pick}<button type="button" class="button" onclick={() => runTest(false, true)}>{t('Pick from sample')}</button>{/if}
          </div>
          <div class="stack">
            <label class="field profile-field"><span class="label">{t('Page URL')}</span>
              <input type="text" placeholder={origin + '/page'} spellcheck="false" autocomplete="off" bind:this={target} />
            </label>
            <p class="muted">{t('Preview URL contacts this site and checks robots.txt. Only preview pages you are authorized to access.')}</p>
            <button type="button" class="button" aria-disabled={pending ? true : undefined} onclick={() => runTest(true, false, inspectAll)}>{t('Preview URL')}</button>
            {#if pick}<button type="button" class="button" onclick={() => runTest(true, true)}>{t('Pick from URL')}</button>{/if}
          </div>
        </div>
        {#if picker?.items.length}
          <div class="extraction-picker" role="group" aria-label={t('Page elements')}>
            {#each picker.items as item}
              <button type="button" class="button" data-tag={item.tag} onclick={() => choose(item)}><small class="muted">{item.tag}</small>{item.label}</button>
            {/each}
          </div>
        {/if}
        <p class="profile-extraction-status" role="status">{status}</p>
        {#if matches.length}
          <ol class="profile-extraction-values">{#each matches as match}<li><pre>{match === '' ? '(empty value)' : String(match)}</pre></li>{/each}</ol>
        {/if}
      </div>
    </details>
    <div class="row">
      <button type="button" class="button" aria-label={fields.name.trim() ? t('Remove rule ') + fields.name.trim() : t('Remove rule')} onclick={remove}>{t('Remove rule')}</button>
    </div>
  </div>
</details>
