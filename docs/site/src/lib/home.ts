import { pageUrl, repo } from '../../site.config.mjs';
import { frontmatter as benchmark } from '../../../benchmark-results/external.md';
import sample from '../../../examples/crawl-report.json';

export { benchmark };

export const intro = 'Sonjoo crawls and audits your site from your own machine, with no account or third-party API key required for core audits. Find broken links, indexability issues, and AI crawler access signals, with evidence for each finding.';
export const accountInfo = 'No account or third-party API key for core audits';
export const platforms = ['macOS', 'Windows', 'Linux'];
export const licenseUrl = `${repo}/blob/main/LICENSE`;
export const releasesUrl = `${repo}/releases/latest`;
export const supportUrl = `${repo}/blob/main/SUPPORT.md`;

export const sampleRule = 'links-broken-internal';
const linkResult = sample.result.categoryResults
  .flatMap(({ results }) => results)
  .find((result) => result.ruleId === sampleRule && result.status === 'fail');
if (!linkResult || !('pageUrl' in linkResult.details) || !('brokenLinks' in linkResult.details)) {
  throw new Error('The saved sample crawl must include broken-link evidence.');
}
const { pageUrl: samplePage, brokenLinks } = linkResult.details;
const target = brokenLinks?.[0];
if (!samplePage || !target) throw new Error('The sample finding is missing its source or target URL.');
export const preview = { page: samplePage, target, measured: sample.result.coverage.measured };

export const homeSections = {
  report: { id: 'what-a-finding-looks-like', title: 'Explore a real audit report' },
  benchmark: { id: 'benchmark-results', title: 'Tested on two sites with known faults' },
  capabilities: { id: 'what-sonjoo-measures', title: 'See what a crawler can reach' },
  download: { id: 'download-sonjoo', title: 'Download Sonjoo' },
  support: { id: 'support-sonjoo', title: 'Support Sonjoo' },
};

export const supportCopy = 'Optional donations help maintain audit rules, improve reports, and keep Sonjoo free and open source.';

export function homeMarkdown() {
  const { report, benchmark: research, capabilities, download, support } = homeSections;
  const { measured, attempted } = sample.result.coverage;
  const { selectedRules, catalogSize } = sample.result.ruleCoverage;
  const { lowerBound, upperBound } = sample.result.scoreReliability;
  const reportGuide = pageUrl('guides/reports-and-coverage').href;
  return {
    introduction: [
      intro,
      `[MIT licensed](${licenseUrl}). ${accountInfo}. Runs on macOS, Windows, and Linux.`,
      `## ${report.title}`,
      `In the pre-generated crawl of a synthetic test site, \`${sampleRule}\` failed on \`${preview.page}\` because \`${target.href}\` returned HTTP ${target.statusCode}.`,
      `Sonjoo measured ${measured} of ${attempted} attempted URLs. The run selected ${selectedRules} of ${catalogSize} rules in the sample catalog and did not request browser measurements. Its possible score spans ${lowerBound}–${upperBound}.`,
      `[Interactive report](${pageUrl().href}#${report.id}) · [Sample exports and reproduction instructions](${reportGuide}#inspect-a-sample-crawl-report)`,
      `## ${research.title}`,
      `${benchmark.score} of ${benchmark.total} planted faults detected. ${benchmark.summary} ${benchmark.method}`,
      `[${benchmark.label}](${benchmark.url}) · [Sonjoo grade sheet](${benchmark.grade})`,
      `## ${capabilities.title}`,
      `[Website crawling](${pageUrl('features/crawling')}) · [Technical SEO and indexability](${pageUrl('features/technical-seo')}) · [Rendered-content analysis](${pageUrl('features/accessibility-performance-rendering')}) · [AI Search Evidence (GEO)](${pageUrl('features/ai-search-extraction')}) · [Local execution and data](${pageUrl('features/privacy-installation')})`,
    ].join('\n\n'),
    closing: [
      `## ${download.title}`,
      `[Latest release on GitHub](${releasesUrl}) · [Installation instructions](${pageUrl('start/install')}#desktop-installers-and-portable-cli-packages)`,
      `## ${support.title}`,
      supportCopy,
      `[Donation instructions](${supportUrl}) · [Contributor guide](${pageUrl('contribute/development')})`,
    ].join('\n\n'),
  };
}
