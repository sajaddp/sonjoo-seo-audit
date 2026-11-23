// Test-only browser executable selection; the pinned audit implementation is unchanged.
const path=require('node:path');
const {chromium}=require(path.join(process.env.SEO_REFERENCE_ROOT,'node_modules/playwright'));
const launch=chromium.launch.bind(chromium);
chromium.launch=options=>launch({...options,channel:undefined,executablePath:process.env.SEO_REFERENCE_CHROMIUM});
