import { columns, highlights, pickColumns, picks, tableMarkdown } from './comparison';
import { pageUrl, repo } from '../../site.config.mjs';
import { frontmatter as benchmark } from './crawlcheck.md';
import release from './release.json';
import sample from '../../../examples/crawl-report.json';

export { benchmark };

export const intro = 'Crawl your site locally with Sonjoo. Find broken links, indexing issues, and AI crawler access problems with evidence for each finding.';
export const accountInfo = 'No account or third-party API key for core audits';
export const platforms = ['macOS', 'Windows', 'Linux'];
export const version = release.tag;
const assetUrl = (name: string) => `${repo}/releases/download/${version}/${name}`;
export const downloads = [
  ['macOS', 'Apple silicon', 'arm64', 'zip'],
  ['Windows', 'x64', 'x64', 'zip'],
  ['Windows', 'ARM64', 'arm64', 'zip'],
  ['Linux', 'x64', 'x64', 'AppImage'],
  ['Linux', 'ARM64', 'arm64', 'AppImage'],
].flatMap(([os, cpu, arch, format]) => {
  const file = `Sonjoo-${version}-${os}-${arch}.${format}`;
  return release.assets.includes(file) ? [{ os, cpu, arch, format, url: assetUrl(file) }] : [];
});
const bundle = `sonjoo-${version}.mcpb`;
export const mcpb = release.assets.includes(bundle) ? assetUrl(bundle) : null;
export const checksums = assetUrl('SHA256SUMS');
if (!/^v\d+\.\d+\.\d+$/.test(version) || (downloads.length !== 0 && downloads.length !== 5) || !release.assets.includes('SHA256SUMS')) {
  throw new Error('The published release is missing portable downloads or SHA256SUMS.');
}

export const licenseUrl = `${repo}/blob/main/LICENSE`;
export const releasesUrl = `${repo}/releases/tag/${version}`;
export const publishedAt = release.publishedAt;
export const releaseDate = new Intl.DateTimeFormat('en-US', {
  dateStyle: 'long', timeZone: 'UTC',
}).format(new Date(publishedAt));
export const supportUrl = pageUrl('contribute/support').pathname;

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

export const homeSections = {
  report: { id: 'what-a-finding-looks-like', title: 'Explore a real audit report' },
  comparison: { id: 'compare-seo-tools', title: 'Sonjoo vs Screaming Frog vs Sitebulb vs Ahrefs' },
  recommendations: { id: 'which-tool', title: 'Which SEO audit tool fits your needs?' },
  benchmark: { id: 'benchmark-results', title: 'Independent evaluation of v1.5.0' },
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
      `[MIT licensed](${licenseUrl}). ${accountInfo}. Runs on macOS with Apple silicon, Windows, and Linux.`,
      `## ${download.title}`,
      `**Latest stable release ${version}** · ${releaseDate} · [Release notes](${releasesUrl}) · [Installation instructions](${pageUrl('start/install')}#open-your-download) · [SHA256SUMS](${checksums})`,
      downloads.map(({ os, cpu, format, url }) =>
        `- [${os} ${cpu} portable (.${format})](${url})`).join('\n'),
      ...(mcpb ? [`[Download the MCP bundle](${mcpb})`] : []),
      `## ${report.title}`,
      `In the pre-generated crawl of a synthetic test site, \`${sampleRule}\` failed on \`${samplePage}\` because \`${target.href}\` returned HTTP ${target.statusCode}.`,
      `Sonjoo measured ${measured} of ${attempted} attempted URLs. The run selected ${selectedRules} of ${catalogSize} rules in the sample catalog and did not request browser measurements. The report shows **Insufficient evidence** because the range of ${lowerBound}–${upperBound} is too wide to rate the site.`,
      `[Interactive report](${pageUrl().href}#${report.id}) · [Sample exports and reproduction instructions](${reportGuide}#inspect-a-sample-crawl-report)`,
      `## ${homeSections.comparison.title}`,
      tableMarkdown(columns, highlights),
      `[Explore the full comparison and sources](${pageUrl('compare/seo-audit-tools')})`,
      `### ${homeSections.recommendations.title}`,
      'Our recommendations for free, local audits.',
      tableMarkdown(pickColumns, picks),
      `## ${research.title}`,
      `${benchmark.score} of ${benchmark.total} points on planted faults. ${benchmark.summary} ${benchmark.method}`,
      `[${benchmark.label}](${benchmark.url}) · [Evidence by release](${pageUrl('guides/methodology')}#evidence-by-release) · [Sonjoo grade sheet](${benchmark.grade})`,
      `## ${capabilities.title}`,
      `[Website crawling](${pageUrl('features/crawling')}) · [Technical SEO and indexability](${pageUrl('features/technical-seo')}) · [Rendered-content analysis](${pageUrl('features/accessibility-performance-rendering')}) · [AI Search Evidence (GEO)](${pageUrl('features/ai-search-extraction')}) · [Local execution and data](${pageUrl('features/privacy-installation')})`,
    ].join('\n\n'),
    closing: [
      `## ${support.title}`,
      supportCopy,
      `[Donation instructions](${supportUrl}) · [Contributor guide](${pageUrl('contribute/development')})`,
    ].join('\n\n'),
  };
}
