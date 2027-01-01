import { t } from '../../../workbench/locale.js';

export function brokenTargets(details) {
  return Array.isArray(details?.brokenLinks)
    ? details.brokenLinks.filter(target => target?.href && Number.isInteger(target.statusCode)) : [];
}

const present = ([, value]) => value != null && value !== '';
const join = values => values.filter(Boolean).join(' · ');

export function structuredEvidence(details, translate = t) {
  if (!details) return null;
  const facts = [
    [translate('Page type'), details.pageType], [translate('Manual review'), details.manualReview], ['Credentials', details.credentialEvidence],
    ['Google Search AI control', details.googleSearchAiControl], ['Direct /llms.txt', details.direct?.state],
  ].filter(present);
  const targets = Array.isArray(details.review?.targets) ? details.review.targets.slice(0,5) : [];
  const structured = details.structuredData;
  const entities = (structured?.entities ?? []).map(({format,type,id,knownType,unknownProperties,search,advisory=[]}) => ({
    title: [format,type,search.eligibility.replaceAll('-',' ')].join(' · '),
    rows: [
      ['Known type', knownType ? translate('Yes') : translate('No')], ['Unknown properties', unknownProperties.join(', ')],
      ['Missing or invalid requirements', search.requiredIssues?.map(key => ({
        'mainEntity.name': 'mainEntity must be a Person or Organization with a name',
        recipeYield: 'Include a serving count in recipeYield when supplying calories (e.g. 4 or “4 servings”)',
        image: 'image must be an HTTP(S) URL or an ImageObject with a URL',
      })[key] ?? key).join(', ')],
      ['Unresolved requirements', search.unresolved?.join(', ')],
      ['Missing recommendations', search.missingRecommended?.join(', ')],
      ['Google Search Central', search.reference, 'url'],
      ['@id', id, 'id'],
      ...advisory.map(check => [check.path, [
        [check.observed,...check.types].join(' · '),
        'Domain (' + check.domain + ') · ' + check.expectedDomains.join(', '),
        'Range (' + check.range + ') · ' + check.expectedRanges.join(', '),
        check.reference,
      ], 'advisory']),
    ].filter(present),
  }));
  const broken = brokenTargets(details);
  const signals = !details.pageType ? [] : (details.signals ?? []).map(signal =>
    typeof signal === 'string' ? signal : join([signal.type,signal.value]));
  const sources = details.sources ?? (Array.isArray(details.brokenLinks) ? details.brokenLinks
    .filter(link => link?.fragment && link.href)
    .map(link => {
      const url = link.destination ? link.destination.split('#')[0] + '#' + link.fragment : link.href;
      return { label: link.originalHref === url ? '' : link.originalHref, url };
    }) : []);
  const access = Array.isArray(details.access) ? details.access.map(bot => [
    join([bot.provider,bot.token]), join([bot.purpose,bot.state,bot.directive ?? 'No matching directive']),
  ]) : [];
  const references = (details.references ?? []).map(ref => join([ref.reference,ref.state]));
  if (!structured && ![facts,targets,broken,signals,sources,access,references].some(list => list.length)) return null;
  return { facts,targets,structured,entities,broken,signals,sources,access,references };
}

// A brief always uses recorded evidence and English labels, independent of the UI locale.
export function briefEvidence(details) {
  const data = structuredEvidence(details, text => text);
  if (!data) return [];
  return [
    ...data.facts.map(([,value]) => value),
    ...data.targets,
    ...data.entities.flatMap(entity => entity.rows.map(([,value]) => Array.isArray(value) ? value.join('') : value)),
    ...data.broken.map(({href,statusCode}) => href + ' · HTTP ' + statusCode),
    ...data.signals,
    ...data.sources.map(({label,url}) => join([label,url])),
    ...data.access.map(join),
    ...data.references,
  ];
}
