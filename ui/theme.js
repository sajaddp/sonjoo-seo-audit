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
    control.value = preference;
    control.closest('label').hidden = false;
    control.addEventListener('change', () => {
      apply(control.value);
      try {
        if (preference === 'system') storage?.removeItem(key);
        else storage?.setItem(key, preference);
      } catch {
        // The current page can still use the selected theme.
      }
    });
    window.addEventListener('storage', (event) => {
      if (event.storageArea !== storage || (event.key !== key && event.key !== null)) return;
      apply(event.newValue);
      control.value = preference;
    });
  });
})();
