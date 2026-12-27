import assert from 'node:assert/strict';
import { compareQueries, contentEvidence, ctrAnalysis, missingTerms, queryRows, repairExposure } from '../ui/workbench/search-insights.js';

const a = 'https://example.test/a';
const b = 'https://example.test/b';
const result = (clicks, impressions, position = 5) => ({ clicks, impressions, position, ctr: clicks / impressions });
const byQuery = {
  'MyBrand shoes': { [a]: result(1, 100), [b]: result(10, 100) },
  'MY BRAND hats': { [a]: result(16, 200) },
  'MyBrand bags': { [a]: result(14, 100) },
  'shoes': { [a]: result(90, 100), [b]: result(0, 0) },
  'MyBrand': { [b]: result(50, 100, 1) },
};
const rows = queryRows(byQuery);
assert.equal(rows.length, 6);
assert.equal(rows[0].impressions, 200);
assert.deepEqual(missingTerms('RED shoes red', 'Red shoelaces'), ['shoes']);
assert.deepEqual(missingTerms('خرید کفش', 'کفش'), ['خرید']);
const terms = ['mybrand', 'my brand'];
const overall = ctrAnalysis(rows, terms, 'brand', '');
assert.equal(overall.bands[1].ctr, 41 / 500);
assert.equal(overall.bands[1].samples, 4);
assert.equal(overall.bands[0].baseline, null);
const selection = ctrAnalysis(rows, terms, 'brand', 'shoes');
assert.equal(selection.bands[0].baseline, 41 / 500);
assert.equal(selection.bands[0].ctr, 11 / 200);
assert.equal(selection.details[0].baseline, 40 / 400);
assert.equal(selection.details[0].peers, 3);
assert(Math.abs(selection.details[0].gap + 9) < 1e-8);
assert.equal(ctrAnalysis(rows, terms, 'other', '').details.length, 1);
assert.equal(ctrAnalysis(rows.slice(0, 1), [], 'all', '').details[0].gap, null);

const sparse = ctrAnalysis([...rows, { query: 'rare', url: b, ...result(0, 3) }], [], 'all', 'rare');
assert.equal(sparse.bands[0].gap, null);
assert.equal(sparse.details[0].gap, null);
assert.equal(ctrAnalysis(rows, terms, 'brand', '').details[0].url, a);
const devices = {
  MOBILE: { shoes: { [a]: result(5, 50) } },
  DESKTOP: { shoes: { [a]: result(15, 50) } },
  '': { shoes: { [a]: result(0, 20) } },
};
assert.deepEqual(Object.values(devices).map(data => ctrAnalysis(queryRows(data), [], 'all', '').bands[0].ctr), [0.1, 0.3, 0]);

const comparisons = compareQueries({
  byQuery: { shoes: { [a]: result(0, 25), [b]: result(5, 25) } },
  comparison: {
    totals: { shoes: result(5, 40), new: result(0, 10), decline: result(0, 30) },
    previousTotals: { shoes: result(5, 40), old: result(20, 200), decline: result(6, 40) },
    previousRows: { shoes: { [a]: result(4, 25), [b]: result(1, 25) } },
  },
});
assert.equal(comparisons[0].delta, -6);
assert.equal(comparisons[1].delta, 0);
assert.equal(comparisons[1].shift, true);
assert.equal(comparisons[1].pages[0].after.clicks, 0);
assert.equal(comparisons.filter(r => r.delta == null).length, 2);

const exposure = repairExposure({
  rows: [['matched', a, '', '', '', a, '7', '80'], ['matched', b, '', '', '', b, '0', '10']],
  repairs: { first: [0, 0], second: [0, 1] }, queries: { byQuery },
}, [{ ruleId: 'first', affectedRuleIds: ['first', 'second'] }, { ruleId: 'other' },
  { ruleId: 'suspected', reviewState: 'needs-verification' }, { ruleId: 'site', targetScope: 'site' }]);
assert.equal(exposure.scores.size, 2);
assert.equal(exposure.scores.get('first').clicks, 7);
assert.equal(exposure.scores.get('first').impressions, 90);
assert.equal(exposure.scores.get('first').pages.length, 2);
assert.equal(exposure.scores.get('other').pages.length, 0);

const sample = { body: 'other text '.repeat(60) + 'کفش قرمز', headings: ['کفش', 'Home'],
  bodyMethod: 'visible-blocks', headingsLimited: false, bodyLimited: true };
const evidence = contentEvidence('قیمت کفش', sample);
assert.deepEqual(evidence.absent, ['قیمت']);
assert.deepEqual(evidence.headings, ['کفش']);
assert.equal(evidence.limited, true);
assert(evidence.excerpt.includes('کفش'));
assert.equal(contentEvidence('page', {}), null);
