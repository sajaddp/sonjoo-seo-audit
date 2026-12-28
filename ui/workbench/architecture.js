import { mount } from 'svelte';
import Architecture from '../studio/src/architecture/Architecture.svelte';

export function renderArchitecture(host, context) {
  host.replaceChildren();
  const { openHash } = mount(Architecture, { target: host, props: { host, context } });
  return openHash;
}
