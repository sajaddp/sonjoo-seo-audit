<script>
  import { urlDetailHref } from '../../../workbench/core.js';
  let { url, reason, topic } = $props();
</script>

<a class="investigation-url-link investigation-address" href={urlDetailHref(url)} data-crawl-url={url}
  onclick={event => event.currentTarget.focus({preventScroll:true})}
  data-reason={reason} data-topic={topic}>{url}</a>
