<script>
  import { mount, onMount, tick, unmount } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { isolateLtr, t } from '../../../workbench/locale.js';
  import { confirmDeletion } from '../Confirm.svelte';
  import { logRequest, nameHint } from '../../../workbench/logs.js';
  import LogActivity from './LogActivity.svelte';
  import LogCoverage from './LogCoverage.svelte';
  import LogStatus from './LogStatus.svelte';
  import LogTabs from './LogTabs.svelte';
  import LogTransfer from './LogTransfer.svelte';

  const options = [
    ['host', 'Fallback host', ''], ['fields', 'Field mapping', 'auto'], ['stream', 'Stream', 'default'],
    ['trustedProxies', 'Trusted proxy CIDRs (comma-separated)', ''],
    ['bot', 'Keep crawlers (names or @groups)', ''], ['includeUrl', 'Include paths and queries (regex)', ''],
    ['excludeUrl', 'Exclude matches first (regex)', ''], ['ignoreQueryKeys', 'Ignore query keys in groups (comma-separated)', ''],
    ['maxEvents', 'Project event limit', 1000000], ['storageMib', 'Database limit (MiB)', 1024],
    ['inputMib', 'Decoded input limit (MiB)', 1024], ['cacheMib', 'SQLite cache (MiB)', 4],
    ['seconds', 'Time limit (seconds)', 3600],
  ];
  const optionsByPage = {
    Overview: ['day', 'key', 'frequency'], Crawlers: ['bot', 'key', 'frequency'], URLs: ['variant', 'most', 'frequency'],
    'Response Codes': ['status', 'most', 'responses'], 'Crawl Budget': ['url', 'most', 'budget'],
    Performance: ['url', 'duration', 'cost'], 'AI traffic': ['ai', 'most', 'frequency'],
  };
  const views = [...Object.keys(optionsByPage), 'Coverage', 'Data Import'];
  const names = new SvelteSet();
  let workspace = $state(), form = $state(), files = $state(), project = $state(), picker = $state();
  let output = $state(), resultLink = $state(), status = $state(), activity = $state(), evidence = $state();
  let saved = $state('');
  let label = $state('Data Import');
  let error = $state('');
  let listError = $state('');
  let message = $state('');
  let response = $state.raw(null);
  let preferences = $state.raw({});
  let zone = $state('UTC');
  let running = $state(false);
  let transferring = $state(false);
  let cancelling = $state(false);
  let canStop = $state(false);
  let dirty = false;
  const busy = $derived(running || transferring);
  const importing = $derived(label === 'Data Import');
  const ready = $derived(response && response.action !== 'preview' && response.result.state !== 'deleted');

  onMount(() => {
    const target = document.getElementById('section-nav');
    target.replaceChildren();
    const tabs = mount(LogTabs, { target, props: {
      views, get project() { return saved; }, get label() { return label; }, get busy() { return busy; },
      show: view => show(view, true, true),
    } });
    logRequest({ action: 'list' }).then(({ projects }) => {
      projects.forEach(addProject);
      if (!project.value) restoreView();
    }).catch(() => listError = t('Could not load projects. Enter a project name and check its status.'));
    return () => { unmount(tabs); };
  });

  function addProject(name) { names.add(name); }

  function updateTitle() {
    document.getElementById('topline-route').textContent = saved ? saved + ' / ' + t(label) : t('Log analysis');
  }

  async function show(view, load = true, focus = false) {
    label = view;
    updateTitle();
    if (load && saved) {
      const state = { logProject: saved, logView: label };
      if (history.state?.logProject !== saved) history.replaceState(state, '');
      else if (history.state.logView !== label) history.pushState(state, '');
    }
    activity.clear();
    if (!importing) output.querySelector('details')?.removeAttribute('open');
    await tick();
    if (optionsByPage[label]) activity.open(load);
    if (focus) workspace.querySelector('form:not([hidden]) h2').focus();
  }

  async function drill(row, query, trigger) {
    await show('URLs', false);
    activity.drill(row, query, async () => {
      await show('Coverage');
      trigger.focus();
    });
  }

  function reset(name) {
    dirty = false;
    form.reset();
    activity.reset();
    evidence.reset();
    saved = project.value = name;
    preferences = {};
    zone = 'UTC';
    response = null;
    error = message = '';
    label = 'Data Import';
    updateTitle();
  }

  async function switchProject() {
    if ((dirty || evidence.hasDraft()) && !window.confirm(t('Switch projects and discard the current import settings and file entries?'))) {
      picker.value = saved;
      return;
    }
    reset(picker.value);
    if (saved) run('status', 'Overview');
    else {
      history.replaceState(null, '');
      await tick();
      project.focus();
    }
  }

  // Restore only the project and view. Queries and online verification stay private to this page.
  function restoreView() {
    const { logProject, logView } = history.state ?? {};
    if (busy || (logProject && (!names.has(logProject) || !views.includes(logView)))) return;
    if (saved === (logProject ?? '')) {
      if (logProject) show(logView);
      return;
    }
    if (dirty || evidence.hasDraft()) return;
    reset(logProject ?? '');
    if (logProject) run('status', logView);
  }

  function sample() {
    if ((dirty || evidence.hasDraft() || project.value) && !window.confirm(t('Replace these entries with a new sample project?'))) return;
    reset('');
    let name = 'sample-logs';
    for (let i = 2; names.has(name); i++) name = 'sample-logs-' + i;
    project.value = name;
    run('sample', 'URLs');
  }

  function remove() {
    confirmDeletion(t('Delete log project {project}?', { project: isolateLtr(saved) }),
      t('This removes the imported events and project settings. Source logs and exported backups remain on disk.'),
      t('Delete project'), () => run('delete'));
  }

  function save(changes) {
    run('preferences', false, { preferences: { ...preferences, ...changes } });
  }

  function revealInvalid(event) {
    for (let parent = event.target.closest('details'); parent; parent = parent.parentNode.closest('details')) parent.open = true;
  }

  async function run(action, open = null, change = {}) {
    if (busy || !project.reportValidity()) return;
    const discard = action === 'status' && !saved && dirty;
    if (discard && !window.confirm(t('Opening a saved project will clear the import settings and file entries. Continue?'))) return;
    if (action === 'import' && !saved && names.has(project.value)) {
      error = 'This project already exists. Open it from Saved projects to add logs, or choose another name.';
      project.focus();
      return;
    }
    const request = { project: project.value, action, ...change };
    if (action === 'import' || action === 'preview') {
      request.files = files.value.split('\n').map(s => s.trim()).filter(Boolean);
      request.options = {};
      for (const [key, value] of new FormData(form)) {
        if (key === 'header') request.options.header = true;
        else if (key === 'trustedProxies' || key === 'ignoreQueryKeys') request.options[key] = value.split(',').map(s => s.trim()).filter(Boolean);
        else if (value) request.options[key] = form.elements[key].type === 'number' ? Number(value) : value;
      }
    }
    if (action === 'delete') request.confirm = true;
    activity.clear();
    if (action !== 'preview') evidence.update();
    cancelling = false;
    const trigger = document.activeElement;
    running = true;
    response = null;
    error = '';
    message = 'Checking project…';
    try {
      let result = await logRequest(request);
      while (result.state === 'running') {
        canStop = true;
        const p = result.progress;
        message = p ? 'File ' + p.file + ' of ' + p.files + ' · ' + p.decodedBytes.toLocaleString() + ' decoded bytes · ' + p.events.toLocaleString() + ' events so far' : 'Starting import…';
        await new Promise(resolve => setTimeout(resolve, 500));
        result = await logRequest({ project: request.project, action: cancelling ? 'cancel' : 'status' });
      }
      if (result.state === 'deleted') {
        names.delete(request.project);
        history.replaceState(null, '');
        reset('');
      } else if (action !== 'preview') {
        if (discard) { form.reset(); dirty = false; }
        addProject(request.project);
        saved = request.project;
        updateTitle();
        if (!open && importing) history.replaceState({ logProject: saved, logView: label }, '');
        preferences = result.preferences ?? {};
        zone = preferences.zone || 'UTC';
        evidence.update(result.datasets);
        if (action === 'import' && result.state === 'complete') dirty = false;
      }
      response = { project: request.project, action, result };
    } catch (reason) {
      error = reason.message;
    } finally {
      running = canStop = false;
      message = '';
      if (ready && (open || optionsByPage[label])) await show(open || label, true, action === 'sample');
      await tick();
      if (document.activeElement === document.body) {
        if (action === 'delete' && !project.value) project.focus();
        else if (action === 'import' && importing) resultLink?.focus();
        else if (trigger === picker || trigger === status) trigger.focus();
      }
      if (action === 'import' || action === 'preview') output.scrollIntoView({ block: action === 'preview' ? 'start' : 'nearest' });
    }
  }
</script>

<svelte:window onpopstate={restoreView}/>

{#snippet fields(list)}
  {#each list as [name, text, value]}
    <label class="field"><span class="label">{t(text)}</span>
      {#if typeof value === 'number'}
        <input dir="ltr" {name} type="number" min="1" defaultValue={value} required/>
      {:else}
        <input dir="ltr" {name} defaultValue={value}/>
      {/if}
    </label>
  {/each}
{/snippet}

<header class="page-header">
  <div class="page-heading"><h1>{t('Log analysis')}</h1></div>
  <div class="page-actions">
    <button type="button" class="button" hidden={!saved && !listError} disabled={busy} bind:this={status} onclick={() => run('status')}>{t('Check status')}</button>
    <button type="button" class="button" hidden={!canStop} disabled={cancelling} onclick={() => cancelling = true}>{t('Cancel import')}</button>
  </div>
</header>
<section class="log-header">
  <div class="row log-project">
    <label class="field" hidden={!names.size}><span class="label">{t('Saved projects')}</span>
      <select bind:this={picker} disabled={busy} value={saved} onchange={switchProject}>
        <option value="">{t('New project')}</option>
        {#each names as name (name)}<option value={name}>{name}</option>{/each}
      </select>
    </label>
    <label class="field" hidden={!!saved}><span class="label">{t('Project')}</span>
      <input bind:this={project} dir="ltr" required maxlength="64" pattern="[a-z0-9_\-]+" placeholder="example-site" aria-describedby="project-hint" disabled={busy}/>
    </label>
    <span class="muted" hidden={!saved}>{t('Report time zone ·')} {preferences.zone || 'UTC'}</span>
    <small class="muted" id="project-hint" hidden={!!saved}>{nameHint}</small>
  </div>
  <p class="muted" role="status">{listError}</p>
  <div class="row log-tools">
    {#key saved}
      <details class="log-manage" hidden={!saved} inert={busy}>
        <summary>{t('Manage project')}</summary>
        <div class="row">
          <label class="field"><span class="label">{t('Project time zone (IANA)')}</span><input bind:value={zone} placeholder="Europe/Lisbon" maxlength="80"/></label>
          <button type="button" onclick={() => save({ zone: zone.trim() })}>{t('Save time zone')}</button>
          <button type="button" class="button danger" onclick={remove}>{t('Delete project')}</button>
        </div>
      </details>
      <LogTransfer project={saved} disabled={running} bind:busy={transferring} {addProject}/>
    {/key}
  </div>
  <section class="log-status" aria-live="polite" bind:this={output}>
    {#if error}<p role="alert">{error}</p>
    {:else if response}
      <LogStatus {...response} {run} {importing}/>
      {#if ready && importing}
        <button type="button" bind:this={resultLink} onclick={() => show('Overview', true, true)}>{t('View results')}</button>
      {/if}
    {:else}{message}{/if}
  </section>
</section>
<div class="log-workspace" bind:this={workspace} inert={busy} oninvalidcapture={revealInvalid}>
  <select aria-label={t('Log view')} class="log-switcher" hidden={!saved} value={label} onchange={event => show(event.currentTarget.value)}>
    {#each views as view}<option value={view}>{t(view)}</option>{/each}
  </select>
  <form class="stack log-import" bind:this={form} hidden={!importing} oninput={() => dirty = true}
    onsubmit={event => { event.preventDefault(); run('import'); }}>
    <h2 tabindex="-1">{t('Access logs')}</h2>
    <p class="muted">{t('Place files, ZIPs or folders in ')}<code dir="ltr">~/.sonjoo/log-input</code>{t(' or the log-input folder of your custom Sonjoo home. Enter one name per line, oldest first.')}</p>
    <label class="field"><span class="label">{t('Access log filenames')}</span>
      <textarea bind:this={files} dir="ltr" required rows="3" placeholder={'access.log.1.gz\naccess.log'} spellcheck="false" disabled={busy}></textarea>
    </label>
    <details>
      <summary>{t('Log format and resource limits')}</summary>
      <p class="muted">{t('If your log omits the site name, enter its domain in Fallback host, for example shop.example.')}</p>
      <div class="log-options">
        <label class="field"><span class="label">{t('Access log format')}</span>
          <select name="format">
            {#each ['auto', 'common', 'w3c', 'elb', 'haproxy', 'json', 'csv', 'tsv'] as format}<option value={format}>{format}</option>{/each}
          </select>
        </label>
        {@render fields(options.slice(0, 4))}
        <label class="field"><span class="label">{t('HAProxy UTC offset')}</span><input name="timezone" dir="ltr" value="+00:00"/></label>
      </div>
      <label><input type="checkbox" name="header"/>{t(' Skip header with manual CSV or TSV mapping')}</label>
      <h3>{t('Filter incoming requests')}</h3><div class="log-options">{@render fields(options.slice(4, 8))}</div>
      <h3>{t('Resource limits')}</h3><div class="log-options">{@render fields(options.slice(8))}</div>
    </details>
    <div class="row">
      <button type="button" onclick={() => form.reportValidity() && run('preview')}>{t('Preview files')}</button>
      <button type="submit" class="button primary" disabled={busy}>{t('Import logs')}</button>
      <button type="button" disabled={busy} hidden={!!saved} onclick={sample}>{t('Try 100 sample URLs')}</button>
    </div>
  </form>
  <LogCoverage bind:this={evidence} project={saved} {label} zone={preferences.zone || 'UTC'} {drill} goToImport={() => show('Data Import')}/>
  <LogActivity bind:this={activity} project={saved} {label} options={optionsByPage[label]} {preferences}
    saveCharts={charts => save({ charts })} compare={() => show('Overview')}/>
</div>
