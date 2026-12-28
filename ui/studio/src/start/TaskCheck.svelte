<script>
  import { t } from '../../../workbench/locale.js';
  import { flushSync, untrack } from 'svelte';
  import { checkRequirements } from './captures.js';

  let { html, url, incomplete, task } = $props();
  let title = $state(untrack(() => task.title ?? ''));
  let expected = $state(untrack(() => task.requirements ?? ''));
  const expanded = untrack(() => !!(task.title || task.requirements));
  let result = $state.raw(null);

  function edit() {
    task.title = title;
    task.requirements = expected;
    result = null;
  }

  function check() {
    // The exported taskCheck panel supports synchronous inspection after a click.
    flushSync(() => result = checkRequirements(html, url, incomplete, title, expected));
  }
</script>

<details class="stack" open={expanded} oninput={edit}>
  <summary>{t('Check task requirements')}</summary>
  <p>{t('Check the same task on another page or source in this replay. The task is cleared when you close replay. No links or forms are activated. Matches do not prove the task works.')}</p>
  <label class="field">{t('Task name')}<input placeholder={t('Contact form')} aria-label={t('Task name')} bind:value={title} /></label>
  <label class="field">{t('One per line · Text, Link (name | URL), Field or Button')}
    <textarea rows="5" aria-label={t('Requirements')} placeholder={'Text: Contact\nLink: Book | /booking\nField: Email\nButton: Send'} bind:value={expected}></textarea>
  </label>
  <button type="button" onclick={check}>{t('Check captured page')}</button>
  <div aria-live="polite">
    {#if result?.error}{result.error}
    {:else if result}
      <strong>{title} · {t('{count} of {total} present', { count: result.count, total: result.evidence.length })}</strong>
      <ul>{#each result.evidence as line}<li>{line}</li>{/each}</ul>
    {/if}
  </div>
</details>
