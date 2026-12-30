<script>
  import { tick, onDestroy } from 'svelte';
  import { language, t } from '../../../workbench/locale.js';
  import { citationText, reviewNarrative } from '../../../workbench/planning.js';

  let { context, restore } = $props();
  const sections = [['findings',t('Prioritized findings')],['categories',t('Category scores and coverage')],['advisory',t('E-E-A-T and GEO evidence')]];
  const pageSections = [['http','HTTP status class'], ['indexability','Indexability'],
    ['incoming','Followed incoming occurrences'], ['referrers','Distinct referring pages · all link types']];
  let filters = $state.raw(new URLSearchParams());
  let format = $state('');
  let values = $state.raw(new Map());
  let busy = $state(false), reviewed = $state(false), text = $state('');
  let feedback = $state(''), previewUrl = $state('');
  let secondCopy = $state(false), failed = $state(false);
  let extras = $state([]), invalid = $state('');
  const pageCharts = $derived(pageSections.some(([key]) => extras.some(section => section.startsWith(key))));
  let dialog, form, charts, submitButton, logo, agency, client, whiteLabel, preview, openPreview, narrative, draft;
  const html = $derived(format === 'client-html');
  const issues = $derived(reviewNarrative(text,values));
  export async function open(type) {
    format = type;
    filters = new URLSearchParams(context.crawlSelection);
    for (const key of ['sort', 'order', 'direction']) filters.delete(key);
    values = context.citations();
    reviewed = false;
    await tick();
    dialog.showModal();
  }
  function clearPreview() {
    if (previewUrl) URL.revokeObjectURL(previewUrl);
    previewUrl = feedback = '';
    failed = false;
    invalid = '';
  }
  onDestroy(clearPreview);
  function close() {
    clearPreview();
    form.reset();
    extras = [];
    charts.open = narrative.open = secondCopy = reviewed = false;
    text = '';
    restore();
  }
  function insert(control) {
    if (!control.value || text.length + control.value.length > draft.maxLength) return;
    draft.setRangeText(control.value,draft.selectionStart,draft.selectionEnd,'end');
    control.value = '';
    draft.dispatchEvent(new Event('input',{bubbles:true}));
    draft.focus();
  }
  async function submit(event) {
    event.preventDefault();
    if (busy) return;
    const selected = new FormData(form).getAll('sections');
    if (!selected.length) {
      invalid = 'sections';
      await tick();
      form.querySelector('[name=sections]').focus();
      return;
    }
    if (issues.length && !reviewed) {
      narrative.open = true;
      draft.focus();
      return;
    }
    const file = logo.files[0];
    if (file?.size > 256 * 1024) {
      invalid = 'logo';
      await tick();
      logo.focus();
      return;
    }
    clearPreview();
    busy = true;
    const body = { agency:agency.value, client:client.value, whiteLabel:whiteLabel.checked, sections:selected };
    if (text.trim()) body.narrative = text;
    const failure = html ? t('Could not generate the HTML. Try again.') : t('Could not generate the PDF. Try again.');
    feedback = html ? t('Preparing HTML…') : t('Preparing PDF…');
    try {
      if (file) {
        const bytes = new Uint8Array(await file.arrayBuffer());
        let binary = '';
        for (const byte of bytes) binary += String.fromCharCode(byte);
        body.logo = btoa(binary);
      }
      const params = new URLSearchParams({ format });
      if (pageCharts) {
        for (const [key, value] of filters) params.append(key, value);
      }
      const response = await fetch(`${context.base}/export?${params}`, {
        method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
      });
      if (!response.ok) {
        const error = await response.json().catch(() => null);
        throw new Error(error?.error?.message ?? failure);
      }
      const url = URL.createObjectURL(await response.blob());
      if (event.submitter === preview) {
        clearPreview();
        previewUrl = url;
        feedback = t('Preview ready. Opens in a new tab.');
        return;
      }
      const filename = response.headers.get('Content-Disposition')?.match(/filename="([a-z0-9.-]+)"/i)?.[1];
      const attachment = document.createElement('a');
      attachment.href = url;
      attachment.download = filename ?? (html ? 'seo-report-client.html' : 'seo-report.pdf');
      form.append(attachment);
      attachment.click();
      attachment.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      if (secondCopy) {
        format = html ? 'pdf' : 'client-html';
        secondCopy = false;
        feedback = t('Download started. Check the settings and download the other format.');
      } else {
        dialog.close();
      }
    } catch (error) {
      failed = true;
      feedback = error.message || failure;
    } finally {
      busy = false;
      await tick();
      if (previewUrl) openPreview.focus();
      else if (dialog.open) (failed ? event.submitter ?? submitButton : submitButton).focus();
    }
  }
</script>
<dialog class="panel report-branding" aria-labelledby="report-branding-title" bind:this={dialog}
  onclose={close} oncancel={e=>{if(busy)e.preventDefault();}}>
  <h2 id="report-branding-title">{t(html?'Brand the HTML report':'Brand the PDF report')}</h2>
  <form class="report-branding-form" bind:this={form} oninput={clearPreview} onsubmit={submit}>
    <div class="brand-names">
      <div class="field"><label for="pdf-agency">{t('Agency name')}</label><input id="pdf-agency" type="text" maxlength="100" bind:this={agency} disabled={busy}/></div>
      <div class="field"><label for="pdf-client">{t('Client name')}</label><input id="pdf-client" type="text" maxlength="100" bind:this={client} disabled={busy}/></div>
    </div>
    <div class="field"><label for="pdf-logo">{t('Agency logo')}</label><input id="pdf-logo" type="file" accept="image/png,.png" aria-describedby={invalid === 'logo' ? 'logo-error' : 'pdf-logo-hint'} bind:this={logo} disabled={busy}/></div>
    {#if invalid === 'logo'}<p id="logo-error" class="report-feedback" role="alert">{t('Choose a PNG logo no larger than 256 KB.')}</p>{/if}
    <p id="pdf-logo-hint" class="muted">{t('PNG up to 256 KB. Report headings are in English.')}</p>
    <label class="pdf-choice"><input type="checkbox" bind:this={whiteLabel} disabled={busy}/>{t('White label · Remove Sonjoo branding')}</label>
    <fieldset class="pdf-sections" disabled={busy}>
      <legend>{t(html?'Include in the HTML':'Include in the PDF')}</legend>
      {#if invalid === 'sections'}<p id="section-error" class="report-feedback" role="alert">{t('Choose at least one report section.')}</p>{/if}
      {#each sections as [value,name]}<label><input type="checkbox" name="sections" aria-describedby={invalid === 'sections' ? 'section-error' : undefined} {value} checked/>{name}</label>{/each}
      {#snippet choices(key, title)}
        <div class="pdf-distribution"><span>{title}</span>
          {#each ['Chart','Table'] as part}<label><input type="checkbox" name="sections" value={key+part} bind:group={extras} aria-label={title+' '+t(part)}/>{t(part)}</label>{/each}
        </div>
      {/snippet}
      <p class="muted">{t('Summary, scope and measurement limits are always included.')}</p>
      <details bind:this={charts}>
        <summary>{t('Charts and tables')}{#if extras.length}{' · '}{t('{count} selected', { count: extras.length.toLocaleString(language) })}{/if}</summary>
        {@render choices('coverage',t('Rule coverage'))}
        {@render choices('outcomes',t('Check outcomes'))}
        <strong>{t('Page distributions')}</strong>
        <p class="muted">{t(filters.size ? 'Only these distributions use the current Pages filters.' : 'All inventory URLs, including missing measurements.')}</p>
        {#each pageSections as [key, title]}{@render choices(key,t(title))}{/each}
      </details>
      {#if filters.size && pageCharts}<p class="muted filter-note">{t('Page distributions use the current Pages filters.')}</p>{/if}
    </fieldset>
    <details class="pdf-narrative" bind:this={narrative}>
      <summary>{t('Custom summary or repair plan')}</summary>
      <div class="field">
        <label for="pdf-narrative">{t('Report text')}</label>
        <p class="muted">{t('Only bracketed citations are checked. Review prose and remove private information before exporting.')}</p>
        <select aria-label={t('Insert evidence')} onchange={e=>insert(e.currentTarget)} disabled={busy}>
          <option value="">{t('Insert evidence')}</option>
          {#each values as [key,source]}<option>{citationText(key,source)}</option>{/each}
        </select>
        <textarea id="pdf-narrative" dir="auto" rows="4" maxlength="3000" bind:this={draft} bind:value={text} oninput={()=>reviewed=false} disabled={busy}></textarea>
        <div role="status">
          {#each issues as [passage,reason,source]}<p><strong>{t(reason)}</strong> · <bdi>{passage}</bdi>{source?' · '+t('Audit evidence')+' '+source:''}</p>{/each}
        </div>
        <label class="pdf-choice" hidden={!issues.length}><input type="checkbox" bind:checked={reviewed} disabled={busy}/>{t('I reviewed these statements.')}</label>
      </div>
    </details>
    {#await context.pdfAvailable then available}
      {#if available}
        <label class="pdf-choice"><input type="checkbox" bind:checked={secondCopy} disabled={busy}/>
          {t(html ? 'Keep settings for a PDF copy' : 'Keep settings for an HTML copy')}</label>
      {/if}
    {/await}
    <p class={failed ? 'report-feedback' : 'muted'} role="status">{feedback}</p>
    <a target="_blank" rel="noopener" href={previewUrl || undefined} hidden={!previewUrl} bind:this={openPreview}>{t('Open PDF preview')}</a>
    <div class="row">
      <button type="submit" bind:this={submitButton} class="button primary" disabled={busy}>{t(html?'Download HTML':'Download PDF')}</button>
      <button type="submit" bind:this={preview} hidden={html} disabled={busy}>{t('Preview PDF')}</button>
      <button type="button" class="button" disabled={busy} onclick={()=>dialog.close()}>{t('Cancel')}</button>
    </div>
  </form>
</dialog>
