try {
  const savedTheme = localStorage.getItem('sonjoo-theme');
  if (savedTheme === 'light' || savedTheme === 'dark') document.documentElement.dataset.theme = savedTheme;
} catch {
  // The system preference remains available without browser storage.
}

try {
  if (localStorage.getItem('sonjoo-compact.v1') === 'true') document.documentElement.classList.add('compact');
} catch { /* Start expanded when preferences are unavailable. */ }

try {
  if (localStorage.getItem('sonjoo-language') === 'fa') {
    document.documentElement.lang = 'fa';
    document.documentElement.dir = 'rtl';
  }
} catch { /* The English shell is usable without storage. */ }
