// Verification only: run the original pinned CLI with an explicit Chromium.
// The only runtime substitution is Playwright's executable selection.
import path from 'node:path';
import {createRequire} from 'node:module';
import {pathToFileURL} from 'node:url';
const [referenceArg, executable, ...args] = process.argv.slice(2);
if (!referenceArg || !executable) throw new Error('Usage: reference_browser_cli.mjs REFERENCE CHROMIUM CLI_ARGS...');
const reference = path.resolve(referenceArg);
const require = createRequire(path.join(reference, 'package.json'));
const {chromium} = require('playwright');
const launch = chromium.launch.bind(chromium);
chromium.launch = options => launch({...options, channel: undefined, executablePath: executable});
const cli = path.join(reference, 'dist/cli.js');
process.argv = [process.execPath, cli, ...args];
await import(pathToFileURL(cli).href);
