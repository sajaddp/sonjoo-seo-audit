<script>
  import { t } from '../../../workbench/locale.js';
  import { api } from '../../../workbench/core.js';
  const labels = { en:'English', fa:'Persian', und:'Other' };
  let language = $state('en');
  let editor, revision = 0;
  let message = $state('');
  let report = $state.raw(null);

  function reset() {
    revision++;
    report = null;
    message = '';
  }
  async function analyze() {
    reset();
    const id = revision;
    message = t('Analyzing…');
    try {
      const data = await api('/api/draft', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ text: editor.value, language }) });
      if (id !== revision) return;
      report = data;
      message = '';
    } catch (error) { if (id === revision) message = error.message; }
  }
</script>

<label class="field">{t('Language')}<select bind:value={language} oninput={reset}>
  {#each Object.entries(labels) as [value,label]}<option {value}>{t(label)}</option>{/each}
</select></label>
<label class="field">{t('Draft text')}<textarea bind:this={editor} dir="auto" rows="8" maxlength="32000" autocomplete="off" oninput={reset}></textarea></label>
<div class="row">
  <button class="primary" onclick={analyze}>{t('Analyze draft')}</button>
  <span class="muted">{t('Sonjoo analyzes this text locally without saving it.')}</span>
</div>
<div class="stack" aria-live="polite">
  {message}
  {#if report}
    <h2>{t('Words')} · {report.words} · {t(labels[language])}</h2>
    {#each report.checks as check}<p>{check.message}</p>{/each}
    <p>{t('Select a phrase to highlight its first use. Percentages compare phrases of the same length.')}</p>
    {#each report.groups as {total,items},i}
      <details>
        <summary>{t(['Words','Bigrams','Trigrams'][i])} · {total}</summary>
        {#each items as item}
          <button type="button" dir="auto" onclick={() => { editor.focus(); editor.setSelectionRange(item.start, item.end); }}>
            {item.example} · {item.count} · {(100 * item.count / total).toFixed(2)}%
          </button>
        {/each}
      </details>
    {/each}
  {/if}
</div>
