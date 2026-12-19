#!/usr/bin/env node
'use strict';
/*
 * foldmark-studio-mcp — thin, hash-verified launcher for the Foldmark
 * Studio MCP server (stdio). Zero dependencies, Node >= 18.
 *
 * Behaviour:
 *  - FOLDMARK_BINARY=/path/to/foldmark overrides everything (no download).
 *  - Otherwise the matching GitHub Release binary for this platform is
 *    downloaded once into a per-version cache dir, verified against the
 *    SHA-256 pinned inside this npm package (bin/hashes.json — never
 *    fetched from the same release, which would verify nothing), and
 *    only then executed with `mcp`. Unverified bytes are never executed.
 *  - stdout is the MCP channel: every diagnostic goes to stderr.
 *  - Unsupported platforms / unpinned hashes fail loud with instructions.
 */
const fs = require('fs');
const path = require('path');
const os = require('os');
const crypto = require('crypto');
const https = require('https');
const zlib = require('zlib');
const { spawn } = require('child_process');

const pkg = require(path.join(__dirname, '..', 'package.json'));
const pins = require(path.join(__dirname, 'hashes.json'));
const VERSION = pkg.version;

function log(msg) { process.stderr.write(`foldmark-studio-mcp: ${msg}\n`); }
function fail(msg) { log(`error: ${msg}`); process.exit(1); }

function run(binary, extraArgs) {
  const child = spawn(binary, ['mcp', ...extraArgs], { stdio: 'inherit' });
  for (const sig of ['SIGINT', 'SIGTERM']) {
    process.on(sig, () => { try { child.kill(sig); } catch (_) {} });
  }
  child.on('error', (err) => fail(`could not start ${binary}: ${err.message}`));
  child.on('exit', (code, signal) => {
    if (signal) process.kill(process.pid, signal);
    else process.exit(code === null ? 1 : code);
  });
}

function sha256File(file) {
  return new Promise((resolve, reject) => {
    const hash = crypto.createHash('sha256');
    const stream = fs.createReadStream(file);
    stream.on('data', (chunk) => hash.update(chunk));
    stream.on('error', reject);
    stream.on('end', () => resolve(hash.digest('hex')));
  });
}

function cacheDir() {
  if (process.env.FOLDMARK_CACHE_DIR) return path.join(process.env.FOLDMARK_CACHE_DIR, VERSION);
  if (process.platform === 'win32') {
    const base = process.env.LOCALAPPDATA || path.join(os.homedir(), 'AppData', 'Local');
    return path.join(base, 'foldmark-mcp', VERSION);
  }
  const base = process.env.XDG_CACHE_HOME || path.join(os.homedir(), '.cache');
  return path.join(base, 'foldmark-mcp', VERSION);
}

function download(url, dest, redirectsLeft) {
  return new Promise((resolve, reject) => {
    const req = https.get(url, { headers: { 'User-Agent': `foldmark-studio-mcp/${VERSION}` } }, (res) => {
      if ([301, 302, 303, 307, 308].includes(res.statusCode) && res.headers.location) {
        res.resume();
        if (redirectsLeft <= 0) return reject(new Error('too many redirects'));
        return resolve(download(res.headers.location, dest, redirectsLeft - 1));
      }
      if (res.statusCode !== 200) {
        res.resume();
        return reject(new Error(`download failed: HTTP ${res.statusCode} for ${url}`));
      }
      const total = Number(res.headers['content-length'] || 0);
      let seen = 0;
      let lastPct = -1;
      const out = fs.createWriteStream(dest);
      res.on('data', (chunk) => {
        seen += chunk.length;
        if (total > 0) {
          const pct = Math.floor((seen / total) * 100);
          if (pct >= lastPct + 10) { lastPct = pct; log(`downloading Foldmark ${VERSION}… ${pct}%`); }
        }
      });
      res.pipe(out);
      out.on('finish', () => out.close(() => resolve()));
      out.on('error', reject);
      res.on('error', reject);
    });
    req.setTimeout(120000, () => req.destroy(new Error('download timed out after 120s')));
    req.on('error', reject);
  });
}


// Minimal ustar reader (zero deps): extract the `foldmark` member of a
// verified .tar.gz release asset. Only regular files with that exact
// basename are considered; paths are never trusted for output location.
function extractFoldmarkFromTarGz(archivePath, destPath) {
  const tar = zlib.gunzipSync(fs.readFileSync(archivePath));
  let offset = 0;
  while (offset + 512 <= tar.length) {
    const header = tar.subarray(offset, offset + 512);
    if (header.every((b) => b === 0)) break;
    const name = header.subarray(0, 100).toString('utf8').replace(/\0.*$/, '');
    const prefix = header.subarray(345, 500).toString('utf8').replace(/\0.*$/, '');
    const fullName = prefix ? `${prefix}/${name}` : name;
    const size = parseInt(header.subarray(124, 136).toString('utf8').trim() || '0', 8);
    const type = String.fromCharCode(header[156]);
    const dataStart = offset + 512;
    if ((type === '0' || type === '\0') && path.basename(fullName) === 'foldmark') {
      fs.writeFileSync(destPath, tar.subarray(dataStart, dataStart + size));
      return true;
    }
    offset = dataStart + Math.ceil(size / 512) * 512;
  }
  return false;
}

async function main() {
  const args = process.argv.slice(2);
  if (args[0] === '--help' || args[0] === '-h') {
    process.stdout.write(
      `foldmark-studio-mcp ${VERSION}\n` +
      'Launches the Foldmark Studio MCP server over stdio.\n' +
      'Set FOLDMARK_BINARY=/path/to/foldmark to use an existing install.\n' +
      'Docs: https://abdullahhassan5147-ops.github.io/foldmark-studio/\n');
    return;
  }
  if (args[0] === '--version' || args[0] === '-V') {
    process.stdout.write(`${VERSION}\n`);
    return;
  }

  const override = process.env.FOLDMARK_BINARY;
  if (override) {
    if (!fs.existsSync(override)) {
      fail(`FOLDMARK_BINARY is set to "${override}" but that file does not exist. ` +
           'Fix the path or unset FOLDMARK_BINARY to use the downloaded binary.');
    }
    run(override, args);
    return;
  }

  const key = `${process.platform}-${process.arch}`;
  const entry = (pins.platforms || {})[key];
  if (!entry) {
    const supported = Object.keys(pins.platforms || {}).join(', ') || 'none yet';
    fail(`unsupported platform ${key}. This release ships a prebuilt binary for: ${supported}. ` +
         'Options: install Foldmark from https://github.com/abdullahhassan5147-ops/foldmark-studio/releases ' +
         'or `cargo install foldmark`, then set FOLDMARK_BINARY to the binary path and retry.');
  }
  if (!/^[0-9a-f]{64}$/i.test(entry.sha256 || '')) {
    fail(`no SHA-256 is pinned for ${key} in this package build, so the binary cannot be ` +
         'verified and will not be downloaded or executed. Install Foldmark from ' +
         'https://github.com/abdullahhassan5147-ops/foldmark-studio/releases and set ' +
         'FOLDMARK_BINARY to the binary path. (Maintainers: run scripts/pin-hashes.mjs ' +
         'against the release SHA256SUMS.txt before publishing.)');
  }

  const dir = cacheDir();
  const binary = path.join(dir, process.platform === 'win32' ? 'foldmark.exe' : 'foldmark');
  const markerPath = path.join(dir, '.verified.json');
  if (fs.existsSync(binary) && fs.existsSync(markerPath)) {
    try {
      const marker = JSON.parse(fs.readFileSync(markerPath, 'utf8'));
      const actual = await sha256File(binary);
      if (marker.assetSha256 === entry.sha256.toLowerCase() &&
          marker.binarySha256 === actual.toLowerCase()) { run(binary, args); return; }
      log('cached binary does not match the pinned release asset; re-downloading.');
    } catch (_) { log('cached install marker unreadable; re-downloading.'); }
    fs.rmSync(binary, { force: true });
    fs.rmSync(markerPath, { force: true });
  }

  fs.mkdirSync(dir, { recursive: true });
  const tmp = path.join(dir, `.download-${process.pid}`);
  try {
    log(`downloading ${entry.asset} (Foldmark ${VERSION}) from GitHub Releases…`);
    await download(entry.url, tmp, 5);
    const actual = await sha256File(tmp);
    if (actual.toLowerCase() !== entry.sha256.toLowerCase()) {
      fs.rmSync(tmp, { force: true });
      fail(`SHA-256 mismatch for ${entry.asset}: expected ${entry.sha256}, got ${actual}. ` +
           'Refusing to execute unverified bytes.');
    }
    if (entry.asset.endsWith('.tar.gz')) {
      if (!extractFoldmarkFromTarGz(tmp, binary)) {
        fs.rmSync(tmp, { force: true });
        fail(`verified archive ${entry.asset} contains no foldmark binary; refusing to continue.`);
      }
      fs.rmSync(tmp, { force: true });
    } else {
      fs.renameSync(tmp, binary);
    }
    if (process.platform !== 'win32') fs.chmodSync(binary, 0o755);
    const binarySha256 = await sha256File(binary);
    fs.writeFileSync(markerPath, JSON.stringify(
      { asset: entry.asset, assetSha256: actual.toLowerCase(), binarySha256 }, null, 2) + '\n');
    log(`verified SHA-256 ${actual}; starting MCP server.`);
  } catch (err) {
    fs.rmSync(tmp, { force: true });
    fail(err.message);
  }
  run(binary, args);
}

main().catch((err) => fail(err && err.message ? err.message : String(err)));
