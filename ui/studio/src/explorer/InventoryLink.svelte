<script>
  import { urlDetailHref } from '../../../workbench/core.js';
  let { url } = $props();
</script>

<a class="investigation-url-link investigation-address" href={urlDetailHref(url)} data-crawl-url={url}>{url}</a>
