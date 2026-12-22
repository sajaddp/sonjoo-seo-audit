import { base } from '../site.config.mjs';

// Each Markdown table describes its section. Keep its name available when a
// screen reader jumps directly to the table, without repeating a visible heading.
export function tableAccessibility({ data }) {
  let heading = data.astro.frontmatter.title;
  return {
    name: 'docs-table-accessibility',
    element: {
      filter: ['h2', 'h3', 'h4', 'table', 'th'],
      visit(node, ctx) {
        if (node.tagName === 'th') {
          return { ...node, properties: { scope: 'col', ...node.properties } };
        } else if (node.tagName === 'table') {
          if (!heading || node.children.some((child) => child.tagName === 'caption')) return;
          const caption = {
            type: 'element',
            tagName: 'caption',
            properties: { class: 'sr-only' },
            children: [{ type: 'text', value: heading }],
          };
          return { ...node, children: [caption, ...node.children] };
        } else {
          heading = ctx.textContent(node);
        }
      },
    },
  };
}

// Reserve the intrinsic square dimensions of the public donation SVGs.
const qrSizes = new Map([
  [base + '/donations/ethereum.svg', 148],
  [base + '/donations/bitcoin.svg', 148],
  [base + '/donations/solana.svg', 164],
]);

export const qrImages = {
  name: 'docs-qr-images',
  element: {
    filter: ['img'],
    visit(node) {
      const size = qrSizes.get(node.properties.src);
      if (!size) return;
      return { ...node, properties: { ...node.properties, width: size, height: size, loading: 'lazy' } };
    },
  },
};

// Let separators inherit the code block’s foreground instead of rendering a
// styled span for each space, quote and delimiter. Keep the source text intact.
export const compactCode = {
  name: 'docs-compact-code',
  hooks: {
    postprocessAnnotations({ codeBlock }) {
      for (const line of codeBlock.getLines()) {
        for (const annotation of [...line.getAnnotations()]) {
          if (annotation.name !== 'Inline style' || annotation.renderPhase !== 'earliest' || !annotation.inlineRange) continue;
          if (annotation.bgColor || annotation.bold || annotation.italic || annotation.underline || annotation.strikethrough) continue;
          const { columnStart, columnEnd } = annotation.inlineRange;
          if (!/[\p{L}\p{N}]/u.test(line.text.slice(columnStart, columnEnd))) {
            line.deleteAnnotation(annotation);
          }
        }
      }
    },
  },
};
