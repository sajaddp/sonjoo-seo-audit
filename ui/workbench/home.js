import { mount } from 'svelte';
import Home from '../studio/src/start/Home.svelte';

export { failureHistoryTitle } from '../studio/src/start/Home.svelte';

export function renderHome(main) {
  main.classList.add('studio-overview');
  main.replaceChildren();
  return mount(Home, { target: main });
}
