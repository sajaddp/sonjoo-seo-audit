import { mount } from 'svelte';
import SearchConsole from '../studio/src/integrations/SearchConsole.svelte';

export function renderSearchConsole(host, data, context) {
  mount(SearchConsole, { target: host, props: { ...data, context } });
}
