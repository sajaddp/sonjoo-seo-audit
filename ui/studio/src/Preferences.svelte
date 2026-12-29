<script lang="ts">
  import { languages, language, t } from '../../workbench/locale.js';

  let error = $state(false);
  function chooseLanguage(event: Event & {currentTarget: HTMLSelectElement}) {
    try {
      localStorage.setItem('sonjoo-language', event.currentTarget.value);
      location.reload();
    } catch {
      event.currentTarget.value = language;
      error = true;
    }
  }
</script>

<section class="settings-appearance">
  <div>
    <h2><label for="settings-language">{t('Dashboard language')}</label></h2>
    <p role="status">{t(error ? 'Could not save your language. Allow site storage and try again.'
      : 'This changes the interface on this device. Audited content stays in its original language.')}</p>
  </div>
  <select id="settings-language" onchange={chooseLanguage}>
    {#each Object.entries(languages) as [code, locale]}
      <option value={code} lang={code} dir={locale.dir as "rtl" | "ltr"} selected={language === code}>{locale.name}</option>
    {/each}
  </select>
</section>
<section class="settings-appearance">
  <div>
    <h2><label for="settings-theme">{t('Appearance')}</label></h2>
    <p>{t('System follows the theme on this device.')}</p>
  </div>
  <select id="settings-theme">
    {#each ['System', 'Light', 'Dark'] as theme}
      <option value={theme.toLowerCase()} selected={theme.toLowerCase() === document.documentElement.dataset.theme}>{t(theme)}</option>
    {/each}
  </select>
</section>
