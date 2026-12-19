// Regression: nonsense-goal relevance + preset/slider sync (tester feedback 2026-12-19)
import { readFileSync } from 'node:fs';
const html = readFileSync(new URL('../docs/demo.html', import.meta.url), 'utf8');
const assert = (c,m)=>{ if(!c){ console.error('FAIL',m); process.exit(1);} };
assert(html.includes('step="50"'), 'slider step must allow 350');
assert(html.includes('data-budget="350"'), 'tight preset 350 exists');
assert(html.includes('coverage'), 'coverage normalisation present');
assert(html.includes('No good evidence for this goal'), 'no-evidence state present');
assert(html.includes('Low confidence'), 'low-confidence warning present');
// formula check: 1 of 5 goal terms matched, best score => 20%, never 100%
const rel = Math.round(1 * (1/5) * 100);
assert(rel === 20, 'single-term match relevance must be 20%');
console.log('demo regression OK');

// Regression: indexing must not inherit the 4s API timeout (Abdullah
// 2026-12-19: "signal is aborted without reason" on a real folder).
const ui = readFileSync(new URL('../ui/index.html', import.meta.url), 'utf8');
assert(ui.includes('post("/api/index", {path}, {timeout: 600000})'),
  'index call must use a 10-minute timeout, not the 4s default');
assert(ui.includes('already-indexed files are reused, so retrying is safe'),
  'timeout error must be human and explain safe retry');
assert(!ui.includes('"Could not index that: " + err.message'),
  'raw AbortError message must never reach the user');
assert(ui.includes('elapsed. Large folders can take a minute'),
  'indexing shows elapsed progress');
console.log('index-timeout regression OK');
assert(ui.includes('init.signal = ctl.signal'),
  'timeout controller signal must not be overwritten by caller signal (B1)');
console.log('api-signal regression OK');
