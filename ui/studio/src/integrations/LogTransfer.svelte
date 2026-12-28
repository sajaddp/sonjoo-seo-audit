<script>
  import { logRequest } from '../../../workbench/logs.js';
  import { isolateLtr, t } from '../../../workbench/locale.js';

  let { project, disabled, busy = $bindable(), addProject } = $props();
  let archive = $state(), budget = $state(), destination = $state();
  let message = $state('');
  let checksum = $state(null);
  let running = $state(false);
  let cancel = $state(false);

  async function transfer(action) {
    const writing = action === 'backup';
    if (!archive.reportValidity() || !budget.reportValidity() || (!writing && !destination.reportValidity())) return;
    if (writing && !window.confirm(t('Save an unencrypted backup of {project} to log-input?', { project: isolateLtr(project) }))) return;
    const target = writing ? project : destination.value;
    const limit = Number(budget.value);
    const request = { action, project: target, files: [archive.value], checksum: checksum ?? undefined, confirm: true, options: { storageMib: limit, inputMib: limit } };
    busy = true;
    checksum = null;
    message = t('Checking project…');
    try {
      let result = await logRequest(request);
      while (result.state === 'running') {
        running = true;
        message = t(writing ? 'Creating backup…' : 'Restoring a new project…');
        await new Promise(resolve => setTimeout(resolve, 400));
        result = await logRequest({ project: target, action: cancel ? 'cancel' : 'status' });
      }
      if (writing) {
        message = t('Saved {file} in log-input · {size} bytes', { file: isolateLtr(archive.value), size: result.size.toLocaleString() });
      } else if (action === 'restorePreview') {
        message = t('Source {project} · Format v{version} · {size} bytes', { project: isolateLtr(result.project), version: result.version, size: result.size.toLocaleString() }) +
          ' · ' + (result.conflict ? t('Name already in use. Choose another name.') : t('New project {name}', { name: isolateLtr(target) }));
        if (!result.conflict) checksum = result.checksum;
      } else {
        addProject(target);
        message = t('Restored {project}. Open it from Saved projects.', { project: isolateLtr(target) });
      }
    } catch (error) {
      message = error.message;
    } finally { running = cancel = busy = false; }
  }
</script>

<details inert={disabled}>
  <summary>{t('Backup and restore')}</summary>
  <fieldset class="stack" disabled={busy} oninput={() => { message = ''; checksum = null; }}>
    <legend>{t('Local project transfer')}</legend>
    <p>{t('Backups contain sensitive data including IP addresses, paths and filenames. They are not encrypted. Only transfer them securely between trusted devices.')}</p>
    <p class="muted">{t('Save to or restore from log-input in your Sonjoo home (normally ~/.sonjoo). Copy the .sonjoo file into that folder on the receiving device.')}</p>
    <div class="log-options">
      <label class="field"><span class="label">{t('Backup filename')}</span>
        <input bind:this={archive} dir="ltr" placeholder="shop.sonjoo" maxlength="255" required value={project ? project + '.sonjoo' : ''}/>
      </label>
      <label class="field"><span class="label">{t('Size limit per file (MiB)')}</span>
        <input bind:this={budget} type="number" min="1" max="16384" value="1024" required/>
      </label>
    </div>
    <div class="row">
      {#if project}<button type="button" onclick={() => transfer('backup')}>{t('Create backup')}</button>{/if}
      <label class="field"><span class="label">{t('Restore as new project')}</span>
        <input bind:this={destination} dir="ltr" placeholder="shop-copy" maxlength="64" required pattern="[a-z0-9_\-]+" value={project ? project.slice(0, 59) + '-copy' : ''}/>
      </label>
      <button type="button" onclick={() => transfer('restorePreview')}>{t('Preview restore')}</button>
    </div>
  </fieldset>
  <div role="status">
    {message}
    {#if checksum}<button type="button" onclick={() => transfer('restore')}>{t('Restore as new project')}</button>{/if}
  </div>
  {#if running}<button type="button" disabled={cancel} onclick={() => cancel = true}>{t('Cancel transfer')}</button>{/if}
</details>
