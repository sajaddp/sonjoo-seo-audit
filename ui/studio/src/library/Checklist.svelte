<script>
  import { onDestroy } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { projectNotes, progress, exportReview } from '../../../workbench/tools.js';

  let { domain } = $props();
  let status = $state('');
  let items = $state(null);
  let loading = $state(false);
  let title = $state('');
  let taskInput = $state(), timer;
  const notes = $derived(projectNotes(domain, '', value => status = value));
  const fields = [['title','Task'],['topic','Topic'],['state',t('Status'),['Pending','Completed','Not applicable']],
    ['priority',t('Priority'),['High','Normal','Low']],['reference','URL or finding ID'],['notes','Review notes']];
  const full = $derived(items?.length >= 500);
  // Commit a topic move after editing so the field stays focused while typing.
  const groups = $derived.by(() => {
    const groups = new Map();
    for (const task of items || []) {
      if (!groups.has(task.topic)) groups.set(task.topic, []);
      groups.get(task.topic).push(task);
    }
    return groups;
  });

  async function load(event) {
    if (!event.currentTarget.open || loading || items) return;
    loading = true;
    status = 'Loading tasks…';
    try {
      items = await notes.read() || [];
      status = '';
    } catch (error) { status = error.message; }
    finally { loading = false; }
  }
  function save() {
    clearTimeout(timer);
    timer = undefined;
    notes.save($state.snapshot(items));
  }
  function changed() {
    notes.changed();
    clearTimeout(timer);
    timer = setTimeout(save, 350);
  }
  function add(topic, title) {
    items.push({topic,title,state:'Pending',priority:'Normal',reference:'',notes:''});
  }
  function starter() {
    add('Editorial','Verify authorship and factual claims');
    add('Editorial','Check the main search intent');
    add('Usability','Try the main conversion on mobile');
    add('Accessibility','Complete the main task using only the keyboard');
    save();
  }
  function append() {
    if (!title.trim()) return taskInput.focus();
    if (full) return;
    add('General', title.trim());
    title = '';
    save();
  }
  function remove(task) {
    if (!confirm('Delete this task?')) return;
    items.splice(items.indexOf(task), 1);
    save();
  }
  onDestroy(() => { if (timer !== undefined) save(); });
</script>

<details class="panel tool-panel" ontoggle={load}>
  <summary>{t('Manual review')}{items ? ' · ' + progress(items) : ''}</summary>
  <p role="status">{status}</p>
  {#if items}
    <div class="stack">
      <p>{t('Saved in the local database. Manual decisions do not change findings or scores.')}</p>
      <label class="field">{t('New task')}<input maxlength="200" dir="auto" disabled={full} bind:value={title} bind:this={taskInput} /></label>
      {#if full}<p role="status">{t('500 tasks reached. Delete a task to add another.')}</p>{/if}
      <div class="row">
        <button type="button" disabled={full} onclick={append}>{t('Add task')}</button>
        <button type="button" onclick={() => exportReview(domain, items)}>{t('Export Markdown')}</button>
      </div>
      <div class="stack">
        {#each groups as [topic, tasks] (topic)}
          <h3>{topic} · {progress(tasks)}</h3>
          {#each tasks as task (task)}
            <details class="stack" onchange={() => { if (timer !== undefined) save(); }}>
              <summary>{[t(task.priority), task.title, t(task.state)].join(' · ')}</summary>
              {#each fields as [name,label,choices]}
                <label class="field">{label}
                  {#if choices}
                    <select bind:value={task[name]} oninput={changed}>
                      {#each choices as choice}<option value={choice}>{t(choice)}</option>{/each}
                    </select>
                  {:else if name === 'notes'}
                    <textarea maxlength="2000" dir="auto" bind:value={task.notes} oninput={changed}></textarea>
                  {:else if name === 'topic'}
                    <input maxlength="2000" dir="auto" value={task.topic} onchange={event => { task.topic = event.currentTarget.value; save(); }} />
                  {:else}
                    <input maxlength="2000" dir="auto" bind:value={task[name]} oninput={changed} />
                  {/if}
                </label>
              {/each}
              <button type="button" onclick={() => remove(task)}>{t('Delete task')}</button>
            </details>
          {/each}
        {:else}
          <p>{t('No manual tasks yet.')}</p><button type="button" onclick={starter}>{t('Use starter checklist')}</button>
        {/each}
      </div>
    </div>
  {/if}
</details>
