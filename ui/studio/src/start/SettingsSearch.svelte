<script>
  import { t } from '../../../workbench/locale.js';
  import Icon from '../Icon.svelte';
  let matches = $state.raw(null);

  function search(event) {
    const input = event.currentTarget;
    const term = input.value.trim().toLowerCase();
    if (!term) {
      matches = null;
      return;
    }
    const results = [];
    for (const group of input.form.querySelectorAll('details')) {
      const heading = group.querySelector('summary');
      if (!heading || group.closest('[hidden]')) continue;
      const match = [...group.querySelectorAll('label')].find(label =>
        label.closest('details') === group && !label.closest('[hidden]') && label.textContent.toLowerCase().includes(term));
      if (match || heading.textContent.toLowerCase().includes(term)) {
        results.push({ group, heading, target: match?.control, name: heading.textContent.trim() });
      }
    }
    matches = results;
  }

  function reveal({ group, heading, target }) {
    for (let parent = group; parent; parent = parent.parentElement.closest('details')) parent.open = true;
    const focus = target && !target.disabled && target.getClientRects().length ? target : heading;
    focus.focus();
    focus.scrollIntoView({ block: 'center' });
  }

  function choose(event) {
    if (event.key !== 'Enter' || event.isComposing) return;
    event.preventDefault();
    if (matches?.length) reveal(matches[0]);
  }
</script>

<div class="setting-search">
  <Icon name="search" size={17} />
  <input type="search" placeholder={t('Find a setting')} aria-label={t('Find a setting')} oninput={search} onkeydown={choose} />
  <div class="setting-matches" aria-live="polite">
    {#if matches}
      {#each matches as match}
        <button type="button" onclick={() => reveal(match)}>{match.name}</button>
      {:else}{t('No matching settings.')}{/each}
    {/if}
  </div>
</div>
