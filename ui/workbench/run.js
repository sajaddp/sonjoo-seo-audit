import { mount } from 'svelte';
import Setup from '../studio/src/start/Setup.svelte';
import Activity from '../studio/src/start/Activity.svelte';

export function renderSetup(main, props) {
  main.classList.add('studio-setup');
  return mount(Setup, { target: main, props });
}

export function renderActivity(main, props) {
  main.classList.add('studio-activity');
  return mount(Activity, { target: main, props });
}
