export function menu(node) {
  function close() {
    node.open = false;
    node.querySelector('summary').focus();
  }
  function key(event) {
    if (event.key === 'Escape' && node.open) { event.preventDefault(); close(); }
  }
  function blur(event) { if (!node.contains(event.relatedTarget)) node.open = false; }
  function click(event) { if (event.target.closest('a')) close(); }
  node.addEventListener('keydown', key);
  node.addEventListener('focusout', blur);
  node.addEventListener('click', click);
  return () => {
    node.removeEventListener('keydown', key);
    node.removeEventListener('focusout', blur);
    node.removeEventListener('click', click);
  };
}
