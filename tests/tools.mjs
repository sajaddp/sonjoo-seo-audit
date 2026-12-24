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
