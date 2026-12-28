<script>
  import { counting } from '../../../workbench/logs.js';
  let { result, action, project, importing, run } = $props();

  function overlap(match) {
    if (window.confirm('Change counting for this rotation? Original events stay on disk.'))
      run('overlap', false, { source: match.source, exclude: !match.excluded, confirm: true });
  }
</script>

{#if action === 'preview'}
  <h2>File preview</h2>
  <p>First 128 lines or 128 KiB per file. Nothing saved. Adjust the mapping below and preview again if needed.</p>
  {#each result.files as file, i}
    {const sample = $derived(file.sample)}
    <div>
      <strong>{[i + 1, file.name, file.state].join(' · ')}</strong>
      {#if file.format}
        <p>{[file.format, file.mapping, file.zone, file.kept + ' kept', file.excluded + ' excluded', file.rejected + ' rejected',
          file.firstRejectedLine && 'First rejection on line ' + file.firstRejectedLine].filter(Boolean).join(' · ')}</p>
      {/if}
      {#if sample}
        <p>{[sample.target, sample.timestamp, sample.offset, 'HTTP ' + (sample.status ?? 'unknown'),
          sample.bytes != null && sample.bytes + ' bytes', sample.timeField && sample.timeField + ' → ' + sample.durationUs + ' µs'].filter(Boolean).join(' · ')}</p>
      {/if}
    </div>
  {/each}
{:else}
  <h2>{project} · {result.state}</h2>
  {#if result.state !== 'deleted'}
    {#if result.reason}<p role="alert">File {result.stoppedAtFile} · {result.reason}</p>{/if}
    <details open={action === 'import' && importing}>
      <summary>{result.events.toLocaleString()} saved event{result.events === 1 ? '' : 's'} · {result.sources} file{result.sources === 1 ? '' : 's'} · {result.storageBytes.toLocaleString()} bytes on disk</summary>
      <p>{result.malformed} malformed · {result.possibleOverlaps} matching records · {result.duplicateFiles ?? 0} duplicates skipped this time</p>
      {#if result.first}<p>{result.first} – {result.last}</p>{/if}
      <p class="muted">Missing fields · {Object.entries(result.missing).map(([k, v]) => k + ' · ' + v).join(', ')}</p>
      {#each result.files ?? [] as file, i}
        <p>{['File ' + (i + 1), file.state, file.source && 'Source ' + file.source,
          file.kept != null && file.kept + ' kept', file.excluded != null && file.excluded + ' excluded', file.rejected != null && file.rejected + ' rejected'].filter(Boolean).join(' · ')}</p>
      {/each}
    </details>
    <div data-import-counts="" hidden={!importing}>
      <p>{counting(result.counting)}</p>
      {#each result.counting.rotations as match}
        <div class="row">
          Source {match.source}{match.previous ? ' · Matches source ' + match.previous : ''} · {match.otherMatches} other matches retained
          {#if match.boundary > 0}
            <button type="button" onclick={() => overlap(match)}>{match.excluded ? 'Restore ' : 'Exclude '}{match.boundary} boundary requests</button>
          {/if}
        </div>
      {/each}
      {#if result.counting.rotationSources > 256}<p>Showing the latest 256 files with matches.</p>{/if}
    </div>
  {/if}
{/if}
