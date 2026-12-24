import { mkdirSync, readdirSync, readFileSync, unlinkSync, writeFileSync } from 'node:fs';
import { ruleCategories } from '../site.config.mjs';

const registryRoot = new URL('../../../assets/audit/', import.meta.url);
const contractRoot = new URL('../../../tests/fixtures/rule_validation/', import.meta.url);
const output = new URL('../src/content/docs/features/rules/', import.meta.url);
const read = (file, root) => readFileSync(new URL(file, root), 'utf8');
const registryCategories = read('areas.tsv', registryRoot).trimEnd().split(/\r?\n/)
  .map((row) => row.split('\t'));
if (JSON.stringify(registryCategories.map(([id, name]) => [id, name])) !==
    JSON.stringify(ruleCategories.map(({ id, name }) => [id, name]))) {
  throw new Error('The rule category routes in site.config.mjs must match the runtime categories.');
}
const rules = new Map(ruleCategories.map(({ id }) => [id, []]));
const ids = new Set();
const options = JSON.parse(read('options.json', registryRoot));

for (const row of read('checks.tsv', registryRoot).trimEnd().split(/\r?\n/)) {
  const [id, category, flags, extra] = row.split('\t');
  if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(id) || ids.has(id) || !rules.has(category) ||
      extra !== undefined || !['-', 'A', 'B', 'BA'].includes(flags)) {
    throw new Error('Invalid rule registry row: ' + row);
  }
  ids.add(id);
  rules.get(category).push({ id, flags });
}

// Replace fixture-specific setup with the equivalent input needed in a real audit.
const reusedInputs = new Map([
  ['The fixture supplies the relevant parsed documents and explicitly stated collection state.', 'Collected page or site evidence. Cross-page findings depend on which target URLs and relationships the crawl records.'],
  ['A fixture page and the relevant raw response or collected measurement are available.', 'The relevant HTML, HTTP response or collected site probe is available.'],
  ['The named source response, chain or browser observations are captured for the fixture.', 'The source response, observed redirect chain or rendered navigation evidence is available, depending on the rule.'],
  ['Local fixture responds to HEAD checks with redirects and terminal status', 'The internal link probe returns response and redirect data.'],
  ['Local fixture provides an independent HEAD response for the HTTP entry', 'The HTTP version of the entry responds to an independent HEAD probe.'],
  ['HTTP fixture sends local Set-Cookie responses; HTTPS-specific checks have synthetic captured inputs', 'The response declares Set-Cookie headers. Secure transport findings depend on the URL scheme and cookie attributes.'],
  ['Local fixture provides deterministic Max-Age values', 'The response declares cookie lifetimes through Set-Cookie headers.'],
  ['Local HTTP fixture serves the page and image response', 'Sonjoo can collect an HTTP response for the referenced image.'],
  ['A narrow-screen alternate declaration and reachable same-origin fixture route for measured cases.', 'The source declares a narrow-screen alternate and Sonjoo can reach the same-origin target.'],
  ['Production crawl includes the local target and linking source pages', 'The crawl collects the target and its linking source pages.'],
]);

// Reviewed contracts sometimes share a description across adjacent checks. Give
// those IDs their specific runtime behavior without duplicating the catalog.
const clarified = {
  'core-title-present': 'Checks for a nonblank HTML document title. An SVG graphic title alone does not provide a document title.',
  'core-title-length': 'Measures the document title in UTF-16 units. A missing or blank title fails, and a nonblank title outside the 30–60 unit editorial range warns.',
  'core-description-length': 'Measures the meta description in UTF-16 units. Missing, blank or out-of-range descriptions warn. The default range is 120–160.',
  'core-canonical-header': 'Compares resolved HTML and HTTP Link canonicals. Distinct targets across the two sources produce a warning.',
  'core-canonical-conflicting': 'Compares resolved HTML and HTTP Link canonicals. Distinct targets across the two sources produce a failure.',
  'crawl-sitemap-url-limit': 'Checks the largest observed count of URL entries or child sitemap entries in one document. Counts above 40,000 warn and counts above 50,000 fail.',
  'crawl-sitemap-size-limit': 'Checks the uncompressed size of collected sitemap documents. Sizes above 40 MiB warn. Sizes above 50 MiB or a sitemap recorded as too large fail.',
  'crawl-canonical-to-noindex': 'Flags a declared canonical that targets a collected page with a noindex directive. This check uses locally observed directives.',
  'crawl-canonical-to-disallowed': 'Flags a canonical target disallowed by the observed robots.txt policy. The rule is unmeasured when the crawl lacks the target evidence.',
  'cwv-inp': 'Compares a valid, nonsimulated interaction timing with the INP thresholds. A browser-generated sample is reported as indicative evidence with the reason synthetic-only.',
  'perf-unused-js': 'Estimates unused external JavaScript source in the rendered session from Chromium coverage ranges. The unusedBytes field reports UTF-16 source units. Transfer size is a separate measurement.',
  'perf-unused-css': 'Estimates unused external CSS source in the rendered session from Chromium usage ranges. The unusedBytes field reports UTF-16 source units. Transfer size is a separate measurement.',
  'a11y-iframe-title': 'Checks that visible frames and iframes have a title or accessible name.',
  'a11y-object-alt': 'Checks that visible object elements have a title, accessible name or readable fallback content.',
  'a11y-input-image-alt': 'Checks that visible image submit controls have alternative text, a title or an accessible name.',
  'a11y-svg-img-alt': 'Checks that visible SVG elements with an image or graphics role have a direct SVG title or an accessible name.',
  'geo-ai-preferences': 'Reports Content-Usage preferences on the response and in robots.txt, including scope, invalid statements and conflicts. This optional evidence does not affect scores.',
  'geo-markdown-response': 'Checks for usable Markdown at the origin root through an Accept header probe, then tries the /index.md alternate.',
  'geo-markdown-page': 'Checks for usable Markdown at the audited non-root URL through an Accept header probe, then tries a sibling .md URL. The root has its own check.',
  'geo-pay-per-crawl': 'Looks for payment metadata when an applicable check observes HTTP 402. Sonjoo makes no payments, and a normal entry URL returning 402 fails collection before audit scoring.',
};

function prose(value) {
  return value.trim().replace(/([\\`*_\[\]<>])/g, '\\$1');
}

function sentence(value) {
  const text = prose(value);
  return /[.!?]$/.test(text) ? text : text + '.';
}

function document(title, description, paragraphs) {
  return `---\ntitle: ${JSON.stringify(title)}\ndescription: ${JSON.stringify(description)}\n---\n\n${paragraphs.join('\n\n')}\n`;
}

function rulesIn({ id, name }) {
  const { category, contracts } = JSON.parse(read(`${id}.json`, contractRoot));
  const entries = rules.get(id);
  const descriptions = new Map(contracts.map((contract) => [contract.rule_id, contract]));
  if (category !== id || descriptions.size !== contracts.length || descriptions.size !== entries.length || !entries.length) {
    throw new Error('Rule contract category does not match the registry: ' + id);
  }

  const count = entries.length === 1 ? '1 check' : `${entries.length} checks`;
  const paragraphs = [
    `Sonjoo groups ${count} under **${name}** (\`${id}\`). Select this category with \`sonjoo audit <url> --categories ${id}\`, or pass the category ID in an [HTTP audit request](../../../api/reference/#start-request-options).`,
    ['eeat', 'geo'].includes(id)
      ? 'This category provides advisory evidence.'
      : 'Report rows indicate whether the evidence contributes to a scored construct or provides diagnostic or advisory context. See [the scoring methodology](../../../guides/scoring-methodology/).',
    '[All audit categories](../) · [Rule settings and interpretation](../#use-a-rule-id)',
  ];
  for (const { id: ruleId, flags } of entries) {
    const contract = descriptions.get(ruleId);
    if (!contract || !['behavior', 'evidence', 'prerequisites'].every((field) => contract[field]?.trim())) {
      throw new Error('Missing rule documentation contract for ' + ruleId);
    }
    const evidence = contract.evidence === 'Encoding delivered by the HTTP fixture and parsed coding.'
      ? 'The received Content-Encoding header and recognized encoding.' : contract.evidence;
    const inputs = reusedInputs.get(contract.prerequisites) ?? contract.prerequisites;
    const details = [`**Inputs.** ${sentence(inputs)}`, `**Evidence.** ${sentence(evidence)}`];
    const conditions = flags.includes('A') ? ['Advisory.'] : [];
    if (flags.includes('B')) conditions.push('Requires Chromium rendering.');
    if (Object.hasOwn(options, ruleId)) conditions.push('Has configurable thresholds or options.');
    if (conditions.length) details.push(conditions.join(' '));

    if (ruleId.startsWith('cwv-')) details.unshift(sentence(contract.policy.replace('; poor', '. Poor')));
    paragraphs.push(`## ${ruleId}`, sentence(clarified[ruleId] ?? contract.behavior), details.join('\n\n'));
  }

  const description = name.length > 13
    ? `Look up Sonjoo audit rules for ${name} by ID. Check the inputs each rule needs and read its evidence in a report.`
    : `Find Sonjoo audit rules in the ${name} category by ID. See what each check measures and how to read its evidence in a report.`;
  return document(`${name} audit rules`, description, paragraphs);
}

const categoryLinks = ruleCategories.map(({ id, name }) => `| [${name}](./${id}/) | \`${id}\` | ${rules.get(id).length} |`);
const pages = new Map([['index.md', document('Sonjoo audit rule catalog',
  'Find Sonjoo audit rules by stable ID and category. See what each check measures and what evidence to look for in a report.', [
    `The Sonjoo audit catalog contains **${ids.size} rules across ${ruleCategories.length} categories**. Each rule page lists the stable IDs reported by Sonjoo and describes the collected evidence.`,
    '## Browse by category',
    ['| Category | Category ID | Rules |', '| --- | --- | ---: |', ...categoryLinks].join('\n'),
    '## Use a rule ID',
    'For example, if a report flags `core-title-present`, open Page basics and check which HTML element the rule reads. Compare the recorded evidence with the response from the affected URL before editing a shared template.',
    'Search the documentation for the rule ID or open its category and copy the heading link. Use the same ID in a report, a rules override, or the CLI explanation. The published catalog follows the documentation checkout. The commands show the rules and options supported by your installed binary.',
    '~~~sh\nsonjoo explain --list\nsonjoo explain --list core\nsonjoo explain core-title-present --json\n~~~',
    'The local [HTTP API](../../api/reference/#routes) lists category IDs and runtime capabilities at `GET /api/info`. An [MCP client](../mcp-agent-skills/) can search the rules with `list_rules`. The CLI [configuration guide](../../cli/configuration/) explains rule options and overrides.',
    '## Interpret scope and coverage',
    'Prerequisites describe the information that must be collected for a rule to run. Some checks use raw HTML or response headers. Others depend on Chromium, optional probes, or multiple collected pages. See the [scoring methodology](../../guides/scoring-methodology/) for eligibility and the [rule validation fixtures](../../contribute/rule-validation/) for how Sonjoo verifies check behavior.',
  ])]]);
for (const category of ruleCategories) pages.set(`${category.id}.md`, rulesIn(category));

mkdirSync(output, { recursive: true });
for (const name of readdirSync(output)) {
  if (name.endsWith('.md') && !pages.has(name)) unlinkSync(new URL(name, output));
}
for (const [name, content] of pages) {
  const destination = new URL(name, output);
  try {
    if (readFileSync(destination, 'utf8') === content) continue;
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
  writeFileSync(destination, content);
}
