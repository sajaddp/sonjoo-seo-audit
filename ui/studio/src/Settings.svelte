<script>
  import Preferences from './Preferences.svelte';
  import AiSettings from './explorer/AiSettings.svelte';
  import GoogleAccount from './integrations/GoogleAccount.svelte';
  import { t } from '../../workbench/locale.js';
  import { confirmDeletion } from './Confirm.svelte';
  import { api } from '../../workbench/core.js';
  import { clearFieldCache } from '../../workbench/tools.js';

  function clearAuditData(local, session) {
    clearFieldCache();
    local.removeItem('sonjoo.bookmarks');
    document.dispatchEvent(new CustomEvent('sonjoo:projects', { detail: [] }));
    for (const key of Object.keys(local)) {
      if (key.startsWith('sonjoo.ga4.') || key.startsWith('sonjoo.rank.') ||
          key.startsWith('sonjoo.inventory.segments.')) local.removeItem(key);
    }
    for (const key of Object.keys(session)) {
      if (key.startsWith('sonjoo.lab.') || key === 'sonjoo-completed-report') session.removeItem(key);
    }
  }

  let status = $state('');
  function clear() {
    status = '';
    confirmDeletion(t('Delete local data?'),
      t('This removes saved audits, comparisons, checklists, target phrases, crawl schedules and the temporary report. It also clears Analytics snapshots, keyword rankings and segments in this browser and performance results in this tab. Log projects and downloaded files remain.'),
      t('Delete local data'), async () => {
        await api('/api/database/clear', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ confirm: true }),
        });
        try {
          clearAuditData(localStorage, sessionStorage);
          status = t('Local database cleared.');
        } catch {
          status = t('Database cleared. Clear site data in your browser to remove cached observations.');
        }
      });
  }
</script>

<header class="page-header"><div class="page-heading"><h1>{t('Settings')}</h1></div></header>
<div class="workspace-settings">
  <Preferences/>
  <AiSettings/>
  <section class="settings-google" aria-labelledby="google-title"><GoogleAccount settings/></section>
  <section aria-labelledby="sheets-title">
    <div><h2 id="sheets-title">Google Sheets</h2><p>{t('Export audits or filtered log results to your Google Drive.')}</p></div>
    <div class="stack">
      <p>{t('Choose Google Sheets in a report or log view. Review the rows locally before sending.')}</p>
      <div class="row"><a class="button" href="/history">{t('Browse reports')}</a><a class="button" href="/logs">{t('Open log analysis')}</a></div>
    </div>
  </section>
  <section class="settings-database" aria-labelledby="local-database-title">
    <div><h2 id="local-database-title">{t('Local database')}</h2>
      <p>{t('Delete reports, comparisons and schedules on this device. Logs and downloaded files stay on disk.')}</p>
    </div>
    <div class="row"><button class="button danger" onclick={clear}>{t('Clear local database')}</button><p role="status">{status}</p></div>
  </section>
</div>
