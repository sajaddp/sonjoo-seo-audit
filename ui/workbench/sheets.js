import { mount, unmount } from 'svelte';
import Sheets from '../studio/src/integrations/Sheets.svelte';

export function sheetDialog(options) {
  const component = mount(Sheets, {
    target: document.body, props: { ...options, close: () => unmount(component) },
  });
}
