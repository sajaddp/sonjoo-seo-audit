import { unified } from 'unified';
import remarkParse from 'remark-parse';
import remarkGfm from 'remark-gfm';
import source from '../content/docs/compare/seo-audit-tools.md?raw';

// Select rows by name so reordering the guide never changes the shortlist.
const tree = unified().use(remarkParse).use(remarkGfm).parse(source);
const tables = tree.children.filter(node => node.type === 'table').map(table =>
  table.children.map(row => row.children.map(cell => {
    const [text] = cell.children;
    if (cell.children.length !== 1 || text.type !== 'text') {
      throw new Error('Use plain text in comparison cells');
    }
    return text.value;
  })));
const features = tables.flat();

export const [columns] = tables[0];
export const [pickColumns, ...picks] = tables.at(-1)!;
export const highlights = [
  'Server log analysis', 'Free crawling', 'Account required', 'Competitor audits',
  'JavaScript rendering', 'Website speed', 'Indexability checks', 'Google Search Console',
  'Google Analytics 4', 'Open source',
].map(label => {
  const row = features.find(([feature]) => feature === label);
  if (!row) throw new Error('Missing comparison row: ' + label);
  return row;
});

export function tableMarkdown(header: string[], rows: string[][]) {
  return [header, header.map(() => '---'), ...rows].map(row => '| ' + row.join(' | ') + ' |').join('\n');
}
