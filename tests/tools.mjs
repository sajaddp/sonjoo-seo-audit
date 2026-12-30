import './search-insights.mjs';
import './report-planning.mjs';
import assert from 'node:assert/strict';
import * as tools from '../ui/workbench/tools.js';
const source = 'https://example.org/?q=a%26b&q=c&utm_medium=x#test';
const fields = { source: 'خانه 🟢', medium: 'a+b', campaign: 'Sale & news' };
assert.equal(tools.campaign(source, fields).url, undefined);
const link = tools.campaign(source, fields, true).url;
assert.deepEqual(new URL(link).searchParams.getAll('q'), ['a&b', 'c']);
assert.equal(new URL(link).searchParams.get('utm_source'), fields.source);
assert.ok(link.endsWith('#test'));
assert.equal(tools.campaign(link, fields, true).url, link);
assert.equal(tools.matchTarget('خانه، سبز', 'خانه سبز'), 'Full phrase');
assert.equal(tools.matchTarget('Rooftop garden', 'roof garden'), 'Partial');
assert.equal(tools.matchTarget('', 'one'), 'Missing input');
assert.equal(tools.matchTarget('Cats', 'cat'), 'Absent');
assert.equal(tools.progress([{state:'Completed'},{state:'Not applicable'},{state:'Pending'}]),'1 of 2 applicable completed');
import { metrics, imageOccurrences } from '../ui/workbench/distributions.js';
assert.deepEqual(metrics['Alternate regions']({languages:{alternates:['fa-IR','en-IR','x-default']}}),['IR','x-default']);
assert.equal(metrics['Language coverage']({}),'Unmeasured');

assert.equal(metrics['Main text · words']({wordCount:300}), '300–<500');
assert.equal(metrics['H1 · characters']({h1Count:0}),'Absent');
const rank = {query:'SEO',domain:'x.com',range:20,date:'2026-01-01',location:'UK',language:'en',device:'mobile',engine:'Google',state:'outside',complete:true};
const competitor = {...rank,domain:'y.com',state:'ranked',position:1,url:'https://y.com/'};
const gap = row => tools.keywordGaps([row,competitor],'x.com',['y.com'])[0].reason;
assert.equal(gap(rank),'Confirmed gap');
for(const change of [{complete:false},{device:'desktop'},{state:'failed'},{truncated:true},{url:'https://x.com/'}]) assert.notEqual(gap({...rank,...change}),'Confirmed gap');

assert.equal(metrics['Distinct referring pages · all link types']({inlinkCount:0}), 'Unmeasured');
assert.deepEqual(metrics['HTML lang']({languages:{html:['x-default']}}), ['Invalid']);
assert.equal(imageOccurrences({contentStats:{images:[3,2,1]}}, 'Missing alt'), 3);
assert.equal(imageOccurrences({}, 'Missing alt'), null);

const third = {...competitor, domain:'other.org', url:'https://other.org/page'};
const compare = extra => tools.keywordGaps([rank, competitor, extra], 'x.com', ['y.com', 'other.org']).map(item=>item.reason);
assert.deepEqual(compare(third), ['Confirmed gap', 'Confirmed gap']);
for (const change of [{truncated:true}, {complete:false}, {url:'https://other.org.example/'}]) {
  assert.notEqual(compare({...third,...change})[1], 'Confirmed gap');
}

import { summarize } from '../ui/workbench/distributions.js';
const distribution = summarize();
for (let i=0; i<2003; i++) distribution.add({
  languages:{html:['fa'],alternates:['fa-IR','en-IR','x-default']},
  contentStats:{images:[1,0,2,1]},linkScore:40,linkDistance:2,followedOccurrences:i<2000?3:0
});
assert.equal(distribution.groups.get('Alternate regions').get('IR'),2003);
assert.equal(distribution.groups.get('Followed incoming occurrences').get('<1'),3);
assert.equal(distribution.points.length,2000);
assert.deepEqual(distribution.images,[2003,0,4006,2003]);

assert.deepEqual(metrics['HTML region']({languages:{html:['x-default']}}), ['Invalid']);
assert.equal(metrics['Language coverage']({languages:{html:[''], alternates:[]}}), 'Invalid');
assert.equal(metrics['Language coverage']({languages:{html:['fa'], alternates:['en'], truncated:true}}), 'Incomplete');
assert.match(tools.keywordGaps([rank], 'x.com', ['y.com'])[0].reason, /missing sample/);
assert.match(gap({...rank,device:'desktop'}), /incompatible sample/);
assert.throws(()=>gap({...rank,date:'2026-02-31'}), /calendar date/);

import { budgetBand } from '../ui/workbench/distributions.js';
import { matchLanding, disavow } from '../ui/workbench/enrichment.js';
import { difference, recorded, historyDifference, metricSeries } from '../ui/workbench/history-metrics.js';
import { redirectRules } from '../ui/workbench/redirects.js';
import { performanceBand } from '../ui/workbench/performance.js';

const article=tools.schemaDraft('Article',{title:'سلام </script>',url:source},[{name:'رضا'}]);
const block=tools.scriptBlock(article);
assert.equal(block.match(/<\/script>/gi).length,1);
assert.deepEqual(JSON.parse(block.slice(block.indexOf('>')+1,-9)),article);
assert.equal(article.author,'رضا');
assert.deepEqual(tools.schemaDraft('Product',{url:source}).offers,[]);
assert.equal(tools.schemaDraft('Article',{},[{name:'A'},{name:'B'}]).author,'');
for(const i of [0,1,2,3]){
  const weight={bytes:[100,100,100,100],partial:[false,false,false,false]};
  assert.equal(budgetBand(weight,i,100),'Within');
  assert.equal(budgetBand(weight,i,101),'Within');
  assert.equal(budgetBand(weight,i,99),'Over');
  weight.partial[i]=true;
  assert.equal(budgetBand(weight,i,99),'Over · lower bound');
  assert.equal(budgetBand(weight,i,101),'Incomplete');
}
assert.deepEqual(metrics['Rendered · Title']({domChanges:[null,null,{state:'Modified',duplicate:true}]}),['Modified','Multiple declarations']);
assert.equal(metrics['Rendered · Title']({domChanges:'Failed'}),'Failed');
const point = { date: '2026-01-01', state:'observed', checked:3, attempted:4, statusClass:{'2xx':3, none:2}, indexability:{indexable:2,noindex:1} };
const regression = {...point, date:'2026-01-02', statusClass:{'2xx':1,'4xx':1,'5xx':1}, indexability:{noindex:3}};
const trend = metricSeries([point,regression], 'http');
assert.equal(trend[0].value,0);
assert.equal(trend[0].total,3);
assert.equal(trend[0].delta,null);
assert.equal(trend[1].delta,2);
assert.equal(metricSeries([point,regression], 'indexability')[1].delta,-2);
assert.equal(metricSeries([point], 'checked')[0].total,4);
for (const attempted of [0, null, 2, -1, 1.5]) {
  const gap = metricSeries([point,{...point,attempted}], 'checked')[1];
  assert.equal(gap.value,3);
  assert.equal(gap.observed,false);
  assert.equal(gap.delta,null);
}
for (const gap of [{...point,statusClass:{unknown:4}}, {...point,state:'limited'}, {...point,state:'incompatible'}, {...point,statusClass:null}, {...point,statusClass:{none:4}}]) {
  const series = metricSeries([point,gap,regression], 'http');
  assert.equal(series[1].observed,false);
  assert.equal(series[2].delta,null);
}
const testReport=(pages,version=11)=>recorded({audit:{domain:'example.org'},result:{coverage:{measured:pages},run:{crawl:true,measureCwv:true,scoringVersion:version},
  categoryResults:[{categoryId:'links',results:[{ruleId:'test',status:'pass',measuredPages:pages}]}]}});
assert.equal(testReport(4).rules.get('test').affected,0);
assert.equal(testReport(0).rules.get('test').affected,null);
assert.match(difference(testReport(2),testReport(4)) ,/Coverage/);
assert.match(difference(testReport(2),testReport(2,10)),/Version/);
const first = {...testReport(1), start:'https://example.org/product'};
assert.equal(historyDifference(first, first), '');
assert.match(historyDifference(first, {...first, start:'https://example.org/blog'}), /starting URL/);
assert.match(historyDifference(first, {...first, limited:true}), /scope/);
assert.match(historyDifference(first, {unavailable:true}), /unavailable/);
assert.equal(difference(first, {...first, start:'https://another.org/'}), '');
assert.equal(recorded({audit:{domain:'example.org'},result:{scoreReliability:{crawlScopeLimited:true}}}).limited,true);
const landing=matchLanding(['https://a.org/path','https://a.org/other'],{rows:['a.org','b.org'].map(host=>({
  dimensionValues:[{value:host},{value:'/path'}],metricValues:[{value:'5'},{value:'0'}]}))});
assert.deepEqual(landing.map(r=>r.state),['Matched','Unmatched','Missing']);
assert.equal(landing[0].events,'0');
assert.equal(matchLanding(['https://a.org/%D8%B3?q=1'], {rows:[
  {dimensionValues:[{value:'a.org'},{value:'/س?q=1'}],metricValues:[]}
]})[0].state, 'Matched');
assert.equal(tools.fieldAddress('https://a.org/test?q=1#here'), 'https://a.org/test');
assert.equal(recorded({audit:{domain:'a.org'},result:{coverage:{measured:1},
  categoryResults:[{results:[{ruleId:'x',status:'warn',notMeasured:true}]}]}}).rules.get('x').affected,null);
assert.deepEqual(matchLanding(['https://a.org/','http://a.org/'],{rows:[
  {dimensionValues:[{value:'a.org'},{value:'/'}],metricValues:[]}
]}).map(r=>r.state),['Ambiguous']);
const reviewed=disavow('# review\nhttps://sub.bad.org/a\nhttps://sub.bad.org/a\ndomain:bad.org\ndomain:bad.org/path\njavascript:no');
assert.deepEqual(reviewed.invalid,[5,6]);
assert.equal(reviewed.text,'# review\nhttps://sub.bad.org/a\ndomain:bad.org\n');
assert.equal(reviewed.overlap.length,1);
const normalized = disavow([
  '# بررسی', 'https://BAD.org:443/a', 'https://bad.org/a', 'https://bad.org/a?x=1',
  'domain:مثال.test', 'domain:xn--mgbh0fb.test', 'https://مثال.test/خانه',
  'domain:example.org:443', 'https:///bad.org', 'domain:a.org?x', 'https://user@bad.org/',
].join('\r\n'));
assert.deepEqual(normalized.invalid, [8, 9, 10, 11]);
assert.equal(normalized.domains, 1);
assert.equal(normalized.urls, 3);
assert.deepEqual(normalized.overlap, [new URL('https://مثال.test/خانه').href]);
assert.equal(normalized.text, '# بررسی\nhttps://bad.org/a\nhttps://bad.org/a?x=1\ndomain:xn--mgbh0fb.test\n' +
  new URL('https://مثال.test/خانه').href + '\n');
const origin='https://a.org';
const migration=(pairs,fmt='Apache',status=301)=>redirectRules(pairs,origin,fmt,status,false);
assert.throws(()=>migration(origin+'/a '+origin+'/b\n'+origin+'/b '+origin+'/a'),/cycle/);
assert.throws(()=>migration(origin+'/a https://b.org/c'),/origin/);
assert.throws(()=>migration(origin+'/a '+origin+'/b\n'+origin+'/a '+origin+'/c'),/Conflict/);
assert.throws(()=>migration(origin+'/a '+origin+'/b','Vercel',301),/307/);
assert.match(migration(origin+'/a.b '+origin+'/b'),/a\\\.b/);
assert.match(migration(origin+'/a '+origin+'/b','Nginx',302),/return 302/);
assert.equal(JSON.parse(migration(origin+'/a '+origin+'/b','Next.js',307))[0].permanent,false);
assert.equal(JSON.parse(migration(origin+'/a '+origin+'/b','Vercel',308)).redirects[0].permanent,true);
assert.equal(performanceBand('largest-contentful-paint',2500),'Good');
assert.equal(performanceBand('largest-contentful-paint',4000),'Needs improvement');
assert.equal(performanceBand('cumulative-layout-shift',0.251),'Poor');
assert.equal(performanceBand('interaction-to-next-paint',null),'Missing');

const samplePage = { url: 'https://example.org', text: 'one two three four five six seven eight nine ten' };
const comparePages = [1,2].map(position => ({ position, url: 'https://site' + position + '.example', text: 'one two three four five six seven eight tire pressure' }));
const contentGap = tools.topicGaps(samplePage, comparePages, 'en').find(r => r.term === 'tire pressure');
assert.equal(contentGap.support, 2);
assert(Math.abs(contentGap.delta - (1 + Math.log(4 / 3)) / 10) < Number.EPSILON);
assert.deepEqual(contentGap.sources.map(r => r.url), comparePages.map(r => r.url));
assert.deepEqual(tools.topicGaps(samplePage, comparePages.slice(0, 1), 'en'), []);
const spaced = { ...samplePage, text: samplePage.text + ' tire   pressure' };
assert(!tools.topicGaps(spaced, comparePages, 'en').some(r => r.term === 'tire pressure' && r.missing));

import { band } from '../ui/studio/src/architecture/colors.js';
assert.equal(band('index', { indexability: 'http-status', finalStatus: 410 })[0], 'Non-indexable');
assert.equal(band('index', { indexability: 'http-status' })[0], 'Unknown');
assert.equal(band('index', { indexability: 'canonical-elsewhere' })[0], 'Review indexing');
assert.equal(band('index', { indexability: 'non-html' })[0], 'Review indexing');
assert.equal(band('score', { linkScore: null })[0], 'Unknown');
assert.equal(band('score', { linkScore: 0 })[0], '0–<25');
assert.equal(band('depth', { depth: 0, crawlDepth: null })[0], 'Unknown');

import { performanceMeasures } from '../ui/workbench/performance.js';
const perfUrl = 'https://example.test/a?first';
const fieldSample = { url: perfUrl, source: 'crux', device: 'mobile', metrics: { 'largest-contentful-paint': 1200 } };
const [lcp] = performanceMeasures('crux', 'mobile', [
  { ...fieldSample, device: 'desktop', error: 'wrong device' },
  { ...fieldSample, source: 'psi', error: 'wrong source' },
  fieldSample, { ...fieldSample, scope: 'origin' },
]);
assert.equal(lcp.read(fieldSample).band, 'Good');
assert.equal(lcp.read({ url: 'https://example.test/a?second' }).band, 'Query variant');
assert.equal(performanceMeasures('crux', 'mobile', [{ ...fieldSample, scope: 'origin' }])[0].read(fieldSample).band, 'Origin fallback');
assert.equal(performanceMeasures('browser', '', [])[2].read({ url: perfUrl, syntheticInpMs: 125 }).band, 'Synthetic interaction');
const [filteredField] = performanceMeasures('crux', 'mobile', [fieldSample]);
const observation = filteredField.read({ url: 'https://example.test/a?second' });
assert.equal(observation.evidence.url, 'https://example.test/a');
assert.doesNotMatch(JSON.stringify(observation), /first/);
const [chromiumLcp] = performanceMeasures('browser', '', []);
assert.equal(chromiumLcp.read({ url: perfUrl, status: 200, domChanges: 'Failed' }).band, 'Failed');
assert.equal(chromiumLcp.read({ url: perfUrl, status: 200 }).band, 'Missing');

import { depthMeasures } from '../ui/workbench/distributions.js';
const depthRows = [
  { crawlDepth: 0, linkDistance: 0 }, { crawlDepth: 0, linkDistance: 3 },
  { crawlDepth: 5, linkDistance: 1 }, { depth: 10, linkDistance: 12 },
  { crawlDepth: 34, reachability: 'unreachable-linked' }, { crawlDepth: null, depth: 0 },
];
assert.deepEqual(depthRows.map(row => depthMeasures('linked')[0].read(row).band), ['0', '0', '5', '10+', '10+', 'Unmeasured']);
assert.deepEqual(depthRows.map(row => depthMeasures('linked')[1].read(row).band), ['0', '3', '1', '10+', 'No observed path', 'Unmeasured']);
assert.equal(depthMeasures('list')[1].read({ reachability: 'orphan-candidate' }).band, 'Unmeasured');
assert.equal(depthMeasures('linked')[1].read({ reachability: 'orphan-candidate' }).band, 'No observed path');
