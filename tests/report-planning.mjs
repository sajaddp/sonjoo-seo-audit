import assert from 'node:assert/strict';
import { auditHealth, impact, effort, citations, reviewNarrative } from '../ui/workbench/planning.js';
import { summarize } from '../ui/workbench/distributions.js';

import { briefEvidence } from '../ui/studio/src/report/evidence.js';

assert.deepEqual(briefEvidence({ brokenLinks: [
  { href: 'https://example.test/help#refunds', originalHref: '/help#refunds', fragment: 'refunds' },
  { href: 'https://example.test/old#info', originalHref: '/old#info', fragment: 'hours', destination: 'https://example.test/help' },
] }), ['/help#refunds · https://example.test/help#refunds', '/old#info · https://example.test/help#hours']);

const overrides = new Map();
const blocker = { ruleId:'security-https', status:'fail', priorityReason:'Access', affectedUrls:1 };
const shared = { ruleId:'core-title-missing', status:'fail', affectedUrls:4, hypothesis:true };
assert.equal(impact(blocker), 'Critical');
assert.equal(effort(blocker, overrides), 'Large');
assert.equal(impact(shared), 'High');
assert.equal(effort(shared, overrides), 'Medium');
assert.equal(impact({ ...shared, reviewState:'needs-verification' }), 'Verify first');
assert.equal(effort({ ...shared, hypothesis:false }, overrides), 'Unknown');
overrides.set(shared.ruleId, 'Small');
assert.equal(effort(shared, overrides), 'Small');
assert.equal(impact(shared), 'High');

const health = (repairQueue, scope = {}, pages = 10, scoredIssues = false) => auditHealth({
  overallScore: 96, scoreReliability: { state: 'measured', measuredPages: pages, ...scope },
  reportSummary: { repairQueue },
}, pages, scoredIssues);
const failed = { ...shared, scoringRole:'measured', failedPages:4 };
assert.equal(health([]), 'Healthy');
assert.equal(health([failed]), 'Needs attention');
assert.equal(health([failed], {}, 8), 'Poor');
assert.equal(health([{ ...failed, failedPages:1, affectedUrls:9 }]), 'Needs attention');
assert.equal(health([blocker]), 'Poor');
assert.equal(health([], { entryBlocker:'noindex', state:'unavailable' }, 0), 'Critical');
assert.equal(health([], { blockedPages:5 }), 'Poor');
assert.equal(health([], { blockedPages:10 }), 'Critical');
assert.equal(health([], {}, 10, true), 'Needs attention');
assert.equal(auditHealth({ reportSummary:{ fixQueue:[failed] } },10), 'Insufficient data');
assert.equal(auditHealth({ scoreReliability:{ state:'incomplete' }, reportSummary:{ repairQueue:[failed] },
  completionState:'completed-with-gaps' },10), 'Insufficient data');
assert.equal(health([failed], { restrictedRuleSelection:true }), 'Insufficient data');
assert.equal(health([{ ...blocker, reviewState:'needs-verification' }], { state:'incomplete' }), 'Insufficient data');
assert.equal(health([{ status:'warn', scoringRole:'diagnostic' }]), 'Healthy');

const evidence = citations({ page:{}, coverage:{ measured:2, attempted:3 }, categoryResults:[{}] },
  [{ id:'time', status:'fail', row:{ details:{ responseTimeMs:1250 } } }], [blocker, shared], overrides);
const check = text => reviewNarrative(text, evidence);
assert.deepEqual(check(''), []);
assert.deepEqual(check('[pages: 2] [failed rules: 1] [coverage: 66.67%] [time response: 1.25s] [security-https]'), []);
assert.deepEqual(check('[pages: 3]'), [['[pages: 3]', 'Contradiction', '[pages: 2]']]);
assert.equal(check('[old-action]')[0][1], 'Missing action ID');
assert.equal(check('[time response: 1250s]')[0][1], 'Contradiction');
assert.equal(check('[core-title-missing effort: Large]')[0][2], '[core-title-missing effort: Small]');
assert.equal(check('Traffic will increase 50%.')[0][1], 'Unverifiable');
assert.equal(check('[security-https:]')[0][1], 'Unverifiable');
assert.deepEqual(check('Summary\n[pages: 2] will rank.'), [['[pages: 2] will rank.', 'Unverifiable']]);
assert.equal(check('[pages: 2%]')[0][1], 'Unverifiable');

const distribution = summarize();
for (const path of ['news', 'guides']) {
  distribution.add({ url:'https://example.org/'+path+'/post', comparison:{
    state:'Exact duplicate', group:'Group 1', canonical:'Consistent target',
  } });
}
distribution.add({ url:'https://example.org/near', comparison:{ state:'Near candidate' } });
distribution.add({ url:'https://example.org/unmeasured' });
assert.equal(distribution.total, 4);
assert.equal(distribution.cohorts.size, 1);
assert.equal(distribution.groups.get('Duplicate groups · canonical consistency').get('Consistent target'), 2);
assert.equal(distribution.groups.get('Content comparison · path').get('/news/ · Exact duplicate'), 1);
assert.equal(distribution.groups.get('Content comparison · template').get('Unclassified · Exact duplicate'), 2);
assert.deepEqual([...distribution.groups.get('Content comparison')], [['Exact duplicate',2],['Near candidate',1],['Unmeasured',1]]);
assert(!citations({}, [{ id:'time', row:{ details:{ responseTimeMs:1250 } } }], [], overrides).has('time response'));

import { pageShare } from '../ui/studio/src/report/rules.js';
const reach = { pageReach: { affected: 50, measured: 60 } };
assert.equal(pageShare(reach), '83.33%');
assert.equal(pageShare({ pageReach: { affected: 50, measured: 50000 } }), '0.1%');
assert.equal(pageShare({ pageReach: { affected: 50, measured: 0 } }), null);
assert.equal(pageShare({ samplePages: [{}] }), null);
assert.equal(pageShare(reach, {targetScope: 'site'}), null);
assert.equal(pageShare(reach, {affectedUrls: 1}), null);
assert.equal(pageShare(reach, {affectedUrls: 50, affectedRuleIds: ['a','b']}), null);
