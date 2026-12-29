<script>
  import Icon from '../Icon.svelte';
  import { t } from '../../../workbench/locale.js';
  import Campaign from './Campaign.svelte';
  import Draft from './Draft.svelte';
  import KeywordGaps from './KeywordGaps.svelte';

  let { path } = $props();
  const tools = [
    { href: '/tools/utm', title: t('UTM link builder'), icon: 'link', view: Campaign,
      description: t('Add campaign tags to a link so you can see which email, ad or post brought visitors to your site.') },
    { href: '/tools/draft', title: t('Draft content analysis'), icon: 'reports', view: Draft,
      description: t('Paste a draft to count words and find repeated phrases before you publish.') },
    { href: '/tools/keyword-gaps', title: t('Competitor keyword gaps'), icon: 'logs', view: KeywordGaps,
      description: t('Import rankings to find missed keywords or compare your content with organic search results.') },
  ];
  const tool = $derived(tools.find(item => item.href === path));
</script>

<div class="seo-tools">
  <header class="page-header">
    <div class="page-heading">
      {#if tool}<a class="tools-back" href="/tools"><Icon name="arrow" size={16}/>{t('SEO tools')}</a>{/if}
      <h1>{tool?.title ?? t('SEO tools')}</h1>
      <p class="page-description">{tool?.description ?? t('Use these tools without starting an audit or changing a saved report.')}</p>
    </div>
  </header>
  {#if tool}
    <div class="panel tool-panel stack"><tool.view/></div>
  {:else}
    <ul class="tool-directory">
      {#each tools as item}
        <li><a href={item.href}>
          <Icon name={item.icon} size={22}/><div><h2>{item.title}</h2><p>{item.description}</p></div><Icon name="arrow" size={18}/>
        </a></li>
      {/each}
    </ul>
  {/if}
</div>
