export const methods = [['css', 'CSS selector'], ['xpath', 'XPath'], ['regex', 'Regular expression'],
  ['json', 'JSON path'], ['json-ld', 'JSON-LD path'], ['javascript', 'Isolated JavaScript']];
export const examples = { javascript: 'return html.match(/SKU-[0-9]+/g)', css: 'h1, .product-name', xpath: '//h1', regex: 'SKU: ([A-Z0-9-]+)', json: '/products/*/sku', 'json-ld': '/@graph/*/name' };

export function extractionValue(fields) {
  const { name, multiple, max, method, expression, source, group, output, attribute } = fields;
  return {
    name: name.trim(), multiple, ...(multiple ? { max_matches: Number(max) } : {}),
    method, expression, source,
    ...(method === 'regex' ? { group: Number(group ?? 0) } : {
      output, ...(output === 'attribute' ? { attribute: attribute.trim() } : {}),
    }),
  };
}
