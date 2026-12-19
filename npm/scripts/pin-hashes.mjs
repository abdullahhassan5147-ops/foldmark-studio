#!/usr/bin/env node
// Fill bin/hashes.json SHA-256 pins from a release SHA256SUMS.txt.
// Usage: node scripts/pin-hashes.mjs path/to/SHA256SUMS.txt
// Refuses (exit 1, no write) if any platform asset is missing from the
// sums file, so a half-pinned package can never be published.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const hashesPath = path.join(here, '..', 'bin', 'hashes.json');
const sumsPath = process.argv[2];
if (!sumsPath) {
  console.error('usage: node scripts/pin-hashes.mjs path/to/SHA256SUMS.txt');
  process.exit(1);
}
const sums = new Map();
for (const line of fs.readFileSync(sumsPath, 'utf8').split(/\r?\n/)) {
  const m = line.trim().match(/^([0-9a-f]{64})\s+\*?(.+)$/i);
  if (m) sums.set(path.basename(m[2].trim()), m[1].toLowerCase());
}
const pins = JSON.parse(fs.readFileSync(hashesPath, 'utf8'));
let ok = true;
for (const [platform, entry] of Object.entries(pins.platforms)) {
  const hash = sums.get(entry.asset);
  if (!hash) {
    console.error(`MISSING: ${entry.asset} (${platform}) not in ${sumsPath}`);
    ok = false;
  } else {
    entry.sha256 = hash;
    console.log(`pinned ${platform} ${entry.asset} ${hash}`);
  }
}
if (!ok) process.exit(1);
fs.writeFileSync(hashesPath, JSON.stringify(pins, null, 2) + '\n');
console.log(`wrote ${hashesPath}`);
