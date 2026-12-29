<script>
  import { untrack } from 'svelte';
  import { savedSegments } from '../../../workbench/core.js';
  import { allowed, pageSizes } from '../../../workbench/inventory.js';
  import { t } from '../../../workbench/locale.js';
  import Icon from '../Icon.svelte';

  let { grid, site, profile } = $props();
  const key = untrack(() => 'sonjoo.inventory.segments.' + new URL(site).origin);
  const applies = entry => !entry.profile || entry.profile === profile?.id;
  let choices = $state.raw(savedSegments(key).filter(applies));
  let name = $state('');
  let withLayout = $state(false);
  let bindProfile = $state(false);
  let selected = $state('');
  let status = $state('');

  function store(entries, chosen) {
    try {
      localStorage.setItem(key, JSON.stringify(entries));
      choices = entries.filter(applies);
      selected = chosen;
      status = t(selected ? 'Saved on this browser.' : 'Segment removed.');
    } catch { status = t('Browser storage unavailable. The current filters still work.'); }
  }

  function save() {
    const title = name.trim();
    const entries = savedSegments(key);
    if (!title || entries.some(entry => entry.name === title)) {
      status = t('Enter a unique segment name for this site.');
      return;
    }
    if (entries.length >= 50) {
      status = t('Remove a segment before saving more than 50 for this site.');
      return;
    }
    const { applied, limit } = grid.current();
    entries.push({ name: title, query: applied.toString(), profile: bindProfile ? profile?.id : null,
      columns: withLayout ? grid.preferences() : null, size: withLayout ? limit : null });
    store(entries, title);
  }

  function apply() {
    const entry = savedSegments(key).find(item => item.name === selected && applies(item));
    if (!entry) return;
    const query = new URLSearchParams();
    for (const [key, value] of new URLSearchParams(entry.query)) if (allowed.has(key)) query.set(key, value);
    grid.restore(query, 0, pageSizes.includes(entry.size) ? entry.size : undefined, entry.columns, true);
  }
</script>

<details class="investigation-disclosure">
  <summary><span>{t('Saved segments and views')}</span><Icon name="chevronDown" size={15}/></summary>
  <div class="investigation-disclosure-body">
    <div class="investigation-stack">
      <p class="muted">{t('Save applied filters for this site in this browser. Segments may overlap. Apply filters before saving.')}</p>
      <div class="investigation-filter-fields">
        <div class="field investigation-field">
          <label for="segment-name">{t('Segment name')}</label><input id="segment-name" type="text" bind:value={name} maxlength="60" dir="auto"/>
        </div>
        <label><input type="checkbox" bind:checked={withLayout}/> {t('Include columns and page size')}</label>
        {#if profile}<label><input type="checkbox" bind:checked={bindProfile}/> {t('Only for profile')} <bdi>{profile.name}</bdi></label>{/if}
        <button type="button" onclick={save}>{t('Save segment')}</button>
      </div>
      <div class="investigation-filter-fields">
        <div class="field investigation-field">
          <label for="segment-list">{t('Saved segment')}</label>
          <select id="segment-list" bind:value={selected}>
            <option value="">{t('Choose a segment')}</option>
            {#each choices as item}
              <option value={item.name} dir="auto">{item.name}{item.profile ? ' · ' + profile.name : ''}{item.columns ? t(' · view') : ''}</option>
            {/each}
          </select>
        </div>
        <button type="button" disabled={!selected} onclick={apply}>{t('Apply segment')}</button>
        <button type="button" disabled={!selected} onclick={() => store(savedSegments(key).filter(item => item.name !== selected), '')}>{t('Remove segment')}</button>
      </div>
      <p class="muted" role="status">{status}</p>
    </div>
  </div>
</details>
