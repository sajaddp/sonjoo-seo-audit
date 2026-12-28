<script>
  import { untrack } from 'svelte';
  import { api, classificationLabels } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';

  let { overrides = {}, title } = $props();
  const priorityChoices = [['normal', t('Normal')], ['high', t('Higher')], ['low', t('Lower')], ['ignore', t('Hide from fix queue')]];
  const defaults = { priority: 'normal', classification: 'default', fail_ci: false };
  const initial = untrack(() => Object.entries(overrides).filter(([, value]) => value.priority || value.fail_ci || value.classification));
  let preferences = $state.raw(new Map(initial));
  let rules = $state.raw(new Map());
  let loading = $state(false);
  let status = $state('');
  let rule = $state('');
  let draft = $state({ ...defaults });
  let priority;
  const name = id => rules.get(id) ?? id;
  const sorted = $derived([...preferences].sort(([first], [second]) => name(first).localeCompare(name(second))));

  async function load(event) {
    if (!event.currentTarget.open || rules.size || loading) return;
    loading = true;
    status = t('Loading rules…');
    try {
      const catalog = await api('/api/rules');
      rules = new Map(catalog.sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id))
        .map(({ id, name }) => [id, name]));
      status = rules.size ? '' : t('No rules are available.');
    } catch (error) {
      status = error.message + t(' Close and reopen the section to retry.');
    } finally { loading = false; }
  }

  function edit(id) {
    rule = id;
    draft = { ...defaults, ...preferences.get(id) };
  }

  function apply() {
    if (!rule) return;
    preferences = new Map(preferences).set(rule, { ...draft });
    status = t('Settings applied to {name}.', { name: name(rule) });
  }

  export function reset() {
    preferences = new Map([...preferences.keys()].map(id => [id, defaults]));
    status = '';
    edit(rule);
  }

  export function changed() {
    const changes = {};
    for (const [id, value] of preferences) {
      const original = overrides[id] ?? {};
      const entry = {};
      for (const [key, fallback] of Object.entries(defaults)) {
        if ((value[key] ?? fallback) !== (original[key] ?? fallback)) entry[key] = value[key] ?? fallback;
      }
      if (Object.keys(entry).length) changes[id] = { ...original, ...entry };
    }
    return changes;
  }
</script>

<details class="run-disclosure profile-disclosure" ontoggle={load} data-loading={loading || undefined}>
  <summary><span>{title}</span></summary>
  <div class="run-disclosure-body profile-section">
    <p class="muted">{t('By default, failures are issues and warnings stay warnings. Classification changes the label only. Hidden repairs remain in All checks.')}</p>
    <ul class="profile-priorities" hidden={!preferences.size}>
      {#each sorted as [id, value] (id)}
        <li>
          <span>{name(id)}</span>
          <span class="muted">
            {priorityChoices.find(([key]) => key === (value.priority ?? 'normal'))?.[1]}
            {#if classificationLabels[value.classification]} · {classificationLabels[value.classification]}{/if}
            {#if value.fail_ci} {t('· Required in CI')}{/if}
          </span>
          <button type="button" class="button" disabled={!rules.has(id)} aria-label={t('Edit settings for {rule}', { rule: name(id) })}
            onclick={() => { edit(id); queueMicrotask(() => priority.focus()); }}>{t('Edit')}</button>
        </li>
      {/each}
    </ul>
    <div class="profile-grid">
      <label class="field profile-field"><span class="label">{t('Rule to configure')}</span>
        <select value={rule} disabled={!rules.size} onchange={event => edit(event.currentTarget.value)}>
          <option value="">{t('Choose a rule')}</option>
          {#each rules as [id, label]}<option value={id}>{label} ({id})</option>{/each}
        </select>
      </label>
      <label class="field profile-field"><span class="label">{t('Repair priority')}</span>
        <select disabled={!rule} bind:this={priority} bind:value={draft.priority}>
          {#each priorityChoices as [key, label]}<option value={key}>{label}</option>{/each}
        </select>
      </label>
      <label class="field profile-field"><span class="label">{t('Report classification')}</span>
        <select disabled={!rule} bind:value={draft.classification}>
          <option value="default">{t('Use recorded result')}</option>
          {#each Object.entries(classificationLabels) as [key, label]}<option value={key}>{label}</option>{/each}
        </select>
      </label>
    </div>
    <label class="run-toggle"><input type="checkbox" disabled={!rule || rule === 'security-security-txt'} bind:checked={draft.fail_ci} />
      <strong>{t('Require this rule in CI')}</strong></label>
    <small class="muted">{t('A required rule must be selected, measured and pass, even when hidden. The security.txt check is evidence only.')}</small>
    <div class="row profile-actions"><button type="button" class="button" disabled={!rule} onclick={apply}>{t('Apply rule settings')}</button></div>
    <p class="muted" role="status">{status}</p>
  </div>
</details>
