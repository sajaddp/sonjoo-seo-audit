import { isolateLtr, t, language } from '../../../workbench/locale.js';
import { crawlReachability, recordedCrawlDepth } from '../../../workbench/core.js';

export const pageSize = 36;
const number = new Intl.NumberFormat(language, { maximumFractionDigits: 2 });
export const quantity = (value) => Number.isFinite(value) ? number.format(value) : t('Unavailable');
export const scopeHash = 'site-architecture';
export const indexabilityNames = {
  indexable: t('Indexable'),
  noindex: 'Noindex',
  'robots-blocked': t('Blocked by robots.txt'),
  'canonical-elsewhere': t('Canonical elsewhere'),
  redirect: t('Redirect'),
  'redirect-loop': t('Redirect loop'),
  'http-status': t('HTTP error'),
  'non-html': t('Non-HTML or empty'),
  'not-fetched': t('Not fetched'),
};
const measurementNames = {
  measured: t('Measured'),
  'not-fetched': t('Not fetched'),
  'depth-limit': t('Beyond the crawl depth limit'),
  'fetch-failed': t('Fetch failed'),
  'redirect-policy-blocked': t('Redirect blocked by crawl policy'),
  filtered: t('Excluded by crawl filters'),
  'robots-blocked': t('Blocked by robots.txt'),
  nofollow: t('Discovered through nofollow links only'),
};
export const issueNames = {
  broken: t('Broken link targets'),
  orphan: t('Orphan candidates'),
  unmeasured: t('Unmeasured URLs'),
  deep: t('4 or more observed clicks'),
  weak: t('Weaker internal links'),
};

export function status(node) {
  const { status, finalStatus } = node;
  if (!Number.isInteger(status)) return Number.isInteger(finalStatus) ? `HTTP ${finalStatus}` : t('Unavailable');
  return finalStatus && finalStatus !== status ? isolateLtr(`HTTP ${status} → ${finalStatus}`) : `HTTP ${status}`;
}

export { mapLabel as address } from '../../../workbench/architecture-graph.js';

export function linkedFixes(context, node) {
  const matches = [];
  function add(ruleIds, label) {
    const rule = ruleIds.find((id) => context.fixesByRule?.has(id));
    if (rule) matches.push({ rule, label: t(label) });
  }
  if (node.brokenInlinkCount || node.brokenOutlinkCount) {
    add(['links-broken-internal'], 'Review broken-link fixes');
  }
  if (node.orphanCandidate) {
    const rules = ['crawl-sitemap-orphan-urls'];
    if (context.fixesByRule?.get('links-orphan-pages')?.status === 'fail') rules.push('links-orphan-pages');
    add(rules, 'Review orphan findings');
  }
  if (node.linkDistance > 3) add(['links-depth'], 'Review depth findings');
  return matches;
}

export function describeNode(data, node, observedDistances) {
  const measured = measurementNames[node.measurement] ?? t('Unavailable');
  const count = (value) => data.coverage.graphAvailable ? quantity(value) : t('Unavailable');
  const score = Number.isFinite(node.linkScore) ? isolateLtr(`${quantity(node.linkScore)}/${quantity(100)}`) : t('Unavailable');
  const facts = [
    [t('HTTP status'), status(node)], [t('Indexability'), indexabilityNames[node.indexability] ?? t('Unavailable')],
    [t('Shortest observed link distance'), quantity(node.linkDistance)],
    [t('Crawl scheduling depth'), quantity(recordedCrawlDepth(node))],
    [t('Link reachability'), crawlReachability[node.reachability] ?? (node.orphanCandidate ? crawlReachability['orphan-candidate'] : crawlReachability.unknown)],
    [t('Evidence'), measured],
    [t('Internal link score'), score, t('Relative internal link strength in this audit')],
    [t('Recorded URLs linking in'), count(node.inlinkCount)], [t('Internal destinations'), count(node.internalOutlinkCount)],
  ];
  const linkCheck = Number.isInteger(node.brokenLinkStatus);
  if (linkCheck) facts.splice(1, 0, [t('Recorded link check'), `HTTP ${node.brokenLinkStatus}`]);
  const notes = [
    node.brokenInlinkCount > 0 && (linkCheck
      ? 'A recorded link check observed an error on an incoming link.'
      : 'A recorded internal link points to this URL and its response was an error.'),
    node.brokenOutlinkCount > 0 && (node.brokenOutlinkCount === 1
      ? 'One linked destination returned an error.'
      : t('{count} linked destinations returned errors.', { count: quantity(node.brokenOutlinkCount) })),
    node.orphanCandidate && 'Orphan candidate. No incoming links were recorded from the checked pages.',
    node.reachability === 'unreachable-linked' && 'The checked pages contain links to this URL, but no recorded internal-link path connects it to the starting URL.',
    node.inlinkCount === 1 && node.indexability === 'indexable' && node.url !== data.scope.entry
      && 'One checked page links here. If this URL is important, consider linking to it from another relevant page.',
    node.linkDistance > 3 && 'The shortest observed path takes four or more clicks. Review whether a more prominent page should link here.',
    !observedDistances && recordedCrawlDepth(node) > 3
      && 'This URL has a recorded crawl scheduling depth of four or more. Review the recorded incoming links to see how visitors may reach it.',
  ];
  return { facts, notes: notes.filter(Boolean).map(note => t(note)) };
}

export function scopeNotes(data, mode, distance, pathTitle, issue) {
  const unknown = !data.coverage.graphAvailable;
  const notes = [];
  if (pathTitle) notes.push(pathTitle + '.', t('Only visible URLs are linked. Missing paths do not prove a URL is unreachable.'));
  if (mode === 'directory' || mode === 'directory-map') notes.push(t('Folders group visible URLs by path up to six levels. Branches show containment only.'));
  if (mode === 'force') notes.push(t('Spacing reflects the visible links only. It is not a measure of page importance.'));
  if (unknown) notes.push(t('No internal-link graph was recorded for this audit. Recorded URL and HTTP data are still available.'));
  else if (data.coverage.limited) notes.push(t('Crawl coverage is incomplete. Orphan candidates reflect only checked pages.'));
  else notes.push(t('Link evidence covers checked pages only.'));
  if (!distance) notes.push(t('This saved report shows the depth recorded during scheduling. Shortest link distance is unavailable.'));
  else if (data.scope?.mode === 'list') notes.push(t('A URL list has no single starting page for measuring click distance.'));
  else notes.push(t('Link distance counts the shortest observed path from the starting URL.'));
  if (issue === 'broken') notes.push(t('Showing recorded broken destinations. Explore a URL’s links to see the referring pages.'));
  if (issue === 'weak') notes.push(t('This filter shows indexable pages among the lowest recorded internal link scores for this crawl.'));
  return notes.join(' ');
}

export function statusMessage(data, count, lens, offset) {
  const connections = data.links?.truncated ? ' ' + t('Additional connections are available in URL details.') : '';
  if (!count) return t('No recorded URLs match these filters.');
  if (lens && !data.coverage.graphAvailable) return t('Showing the selected URL. Link evidence is unavailable.');
  if (lens) return t('URLs in this network: {count}', { count: isolateLtr(quantity(count)) }) + connections;
  if (data.matches === 1) return t('{count} matching URL.', { count: isolateLtr(quantity(1)) }) + connections;
  return t('Showing {range} of {count} matching URLs.', {
    range: isolateLtr(quantity(offset + 1) + '–' + quantity(offset + count)), count: quantity(data.matches),
  }) + connections;
}
