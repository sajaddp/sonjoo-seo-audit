import { language, t } from '../../../workbench/locale.js';

const counts = new Intl.NumberFormat(language);
export const quantity = value => Number.isFinite(value) ? counts.format(value) : '—';

export function coverageNote(view, data, includeQueries) {
  const c = data.coverage;
  const count = t('{members} of {population} URLs selected.', { members: quantity(c.members), population: quantity(c.population) });
  const enable = c.missing && t('Enable “Save text for content analysis” before crawling.');
  const rows = t('{total} rows.', { total: quantity(data.total) });
  const note = (...parts) => [count, ...parts].filter(Boolean).join(' ');
  if (c.exact === false) return note(t('This aggregate report has no exact page findings.'));
  switch (view) {
    case 'link-ideas':
      if (!c.measured) return note(c.missing
        ? t('Enable “Save text for content analysis” and crawl again to find link suggestions.')
        : t('No indexable pages in this selection.'));
      return note(t('{measured} checked · {missing} missing text · {queries} query matches to test.', c),
        t('Search Console matches first, then longer phrases. Verify links on the live page.'),
        includeQueries && !c.queryData && t('No saved queries. Using page content only.'),
        c.queryLimited && t('Search Console returned a limited sample.'),
        c.incompleteLinks && t('Incomplete link coverage') + '.', rows);
    case 'editorial':
      return note(t('{measured} reviewed, {unsupported} unsupported or unknown language, {mixedScript} with other scripts, {noWords} without reviewable words, {limited} clipped, {missing} missing text.', c),
        enable, c.earlierCapture && t('Earlier captures may include hidden text.'),
        c.languages.length && t('Languages · {names}.', { names: c.languages.join(', ') }),
        t('Review suggestions before applying them.'), rows);
    case 'semantic':
      return note(t('{measured} embedded, {missing} missing text, {unsupported} unsupported or unknown language, {unmatched} without a usable vector, {limited} clipped at capture, {truncated} truncated by the model.', c), enable, rows);
    case 'phrases':
      return note(t('{measured} recorded, {missing} missing, {zero} with zero phrases, {limited} sample limits reached.', c),
        t('Titles and anchors use stored excerpts. Enable text capture for body and headings. Lowercased Unicode words without stemming or language-specific segmentation. Diagnostic only.'), rows);
    case 'findings':
      return note(t('Exact page failures and warnings only.'), rows);
    default:
      return note(t('{matched} of {recorded} recorded links from selected URLs.', { matched: quantity(c.matched), recorded: quantity(c.recorded) }),
        c.externalRecorded ? t('HTML links and recorded JavaScript links.') : t('External link coverage unavailable.'),
        t('Text is limited to 200 characters. Generic wording is assessed on English pages.'), rows);
  }
}
