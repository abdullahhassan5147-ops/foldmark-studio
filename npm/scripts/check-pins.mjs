#!/usr/bin/env node
// prepublishOnly guard: every platform entry must carry a real SHA-256
// pin, and package version must equal hashes.json version.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const pkg = JSON.parse(fs.readFileSync(path.join(here, '..', 'package.json'), 'utf8'));
const pins = JSON.parse(fs.readFileSync(path.join(here, '..', 'bin', 'hashes.json'), 'utf8'));
let ok = true;
if (pkg.version !== pins.version) {
  console.error(`version mismatch: package.json ${pkg.version} != hashes.json ${pins.version}`);
  ok = false;
}
for (const [platform, entry] of Object.entries(pins.platforms)) {
  if (!/^[0-9a-f]{64}$/i.test(entry.sha256 || '')) {
    console.error(`unpinned: ${platform} ${entry.asset} has no SHA-256. Run: npm run pin-hashes -- path/to/SHA256SUMS.txt`);
    ok = false;
  }
  if (!entry.url.includes(`/v${pkg.version}/`)) {
    console.error(`url mismatch: ${platform} url does not contain /v${pkg.version}/: ${entry.url}`);
    ok = false;
  }
}
if (!ok) process.exit(1);
console.log('pins ok');
