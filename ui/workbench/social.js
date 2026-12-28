import { mount, unmount } from 'svelte';
import SocialPreview from '../studio/src/explorer/SocialPreview.svelte';

export function socialPreview(parent, detail, platform, captures) {
  const view = mount(SocialPreview, { target: parent, props: { ...detail, platform, captures, close: () => unmount(view) } });
}
