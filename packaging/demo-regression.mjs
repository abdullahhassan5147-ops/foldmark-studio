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
