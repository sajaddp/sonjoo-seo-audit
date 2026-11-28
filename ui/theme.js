(() => {
  const root = document.documentElement;
  const key = 'sonjoo-theme';
  let preference = 'system';
  let storage;

  function apply(value) {
    preference = value === 'light' || value === 'dark' ? value : 'system';
    if (preference === 'system') delete root.dataset.theme;
    else root.dataset.theme = preference;
  }

  try {
    storage = window.localStorage;
    apply(storage.getItem(key));
  } catch {
    // The CSS system preference still works when browser storage is unavailable.
  }

  document.addEventListener('DOMContentLoaded', () => {
    const control = document.getElementById('theme-preference');
    const menu = control.closest('details');
    const trigger = menu.querySelector('summary');
    const icon = trigger.querySelector('use');
    const selectPreference = () => {
      const option = control.querySelector(`input[value="${preference}"]`);
      const label = option.labels[0];
      option.checked = true;
      icon.setAttribute('href', label.querySelector('use').getAttribute('href'));
      trigger.setAttribute('aria-label', `Color theme: ${label.textContent.trim()}`);
    };
    selectPreference();
    menu.hidden = false;
    control.addEventListener('change', (event) => {
      apply(event.target.value);
      selectPreference();
      try {
        if (preference === 'system') storage?.removeItem(key);
        else storage?.setItem(key, preference);
      } catch {
        // The current page can still use the selected theme.
      }
    });
    const closeMenu = () => {
      menu.open = false;
      trigger.focus();
    };
    control.addEventListener('click', (event) => {
      if (!event.detail) return;
      const option = event.target.closest('.theme-option')?.control;
      if (!option) return;
      if (event.target !== option) {
        // Some browsers forward label clicks to radios without the pointer click count.
        event.preventDefault();
        option.click();
      }
      closeMenu();
    });
    menu.addEventListener('keydown', (event) => {
      if (menu.open && event.key === 'Escape') {
        event.preventDefault();
        closeMenu();
      }
    });
    menu.addEventListener('focusout', (event) => {
      if (event.relatedTarget && !menu.contains(event.relatedTarget)) menu.open = false;
    });
    document.addEventListener('click', (event) => {
      if (menu.open && !menu.contains(event.target)) menu.open = false;
    });
    window.addEventListener('storage', (event) => {
      if (event.storageArea !== storage || (event.key !== key && event.key !== null)) return;
      apply(event.newValue);
      selectPreference();
    });
  });
})();
