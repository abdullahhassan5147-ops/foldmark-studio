# Foldmark Studio 7.0 — design notes

The brief, in one line: a well-made paper notebook meets Google Docs.
The 6.0 design felt machine-made because it used the machine's defaults —
cool neutrals, floating cards, a hero, three features. 7.0 is built the
other way: a stated palette with reasons, editorial type, rules instead of
boxes, and copy that says specific things or nothing.

## Colour theory — the palette is derived, not picked

### Harmony: warm analogous base + near-complementary counterweight

| Colour | Hex | Hue | Role |
|---|---|---|---|
| Paper | `#f7f2e7` | 41° | Page background — warm off-white, like notebook stock |
| Sheet | `#fffdf7` | ~45° | The document surface, a breath lighter than the paper |
| Ink | `#201c16` | 36° | Text — warm black, never blue-black |
| Ink-2 | `#4d463c` | ~35° | Secondary text |
| Muted | `#6f6455` | ~35° | Labels, captions (darkened during review, see below) |
| Rule | `#ded3bd` | ~40° | Hairlines — the structural colour |
| Clothbound green | `#1f5c40` | 152° | **The** accent: actions, links, citations, "in" |
| Pencil rust | `#a64b1f` | 20° | Margin marks only: section numbers, omitted, warnings, preview |

Paper (41°), ink (36°) and rust (20°) form a **warm analogous family** —
neighbouring hues, which is why the page feels like one material rather than
a set of UI colours. Green at 152° sits near the **complement of the
red-orange rust** (20° + 180° = 200°; green is the cooler, quieter side of
that axis), so the two accents create a gentle complementary tension:
green means *go / included / verified*, rust means *pencil note / left out /
careful*. That semantic split is used consistently — evidence citations are
green, omitted citations are rust; the daemon dot is green when live and
rust in preview; an over-budget meter turns rust.

Green was chosen over the more obvious blue/purple (the default "AI product"
accent, and cold against warm paper) and over pure ochre (too close to the
paper hue to carry actions). A deep green is also the colour of clothbound
library bindings and ledger books — the right ancestor for a tool whose job
is keeping your documents in order.

### Temperature balance

Roughly **85% warm surface, 15% cool signal**. Everything you rest your eyes
on — paper, sheet, ink, rules — is warm. The only cool colour is the green,
and it appears exactly where a decision or a fact is: the primary button,
citations, the token meter, links. Warmth carries the mood; coolness carries
the meaning. Dark mode keeps the same temperatures: warm dark browns
(`#1b1712` paper, `#241e17` sheet), never blue-black, with the green lifted
to `#8fc3a5` and rust to `#e0a071` to hold contrast on dark ground.

### Distribution: 60–30–10, with rust rationed

- **60% paper** — background and whitespace.
- **30% sheet + ink** — the document surface and the text on it.
- **10% green** — actions, citations, meter, focus rings.
- **Rust is kept under 2%** — section numerals, the margin line, omitted
  items, the preview banner. If rust were common it would stop meaning
  "pay attention"; rationing is what makes it work.

### Contrast (WCAG ratios, computed)

| Pairing | Ratio | Verdict |
|---|---|---|
| Ink on paper | 15.2 : 1 | AAA |
| Ink on sheet | 16.7 : 1 | AAA |
| Ink-2 on paper | 8.3 : 1 | AAA |
| Green on paper | 7.1 : 1 | AAA |
| Sheet text on green button | 7.8 : 1 | AAA |
| Rust on paper | 5.2 : 1 | AA |
| Rust on rust-wash (preview banner) | 4.8 : 1 | AA |
| Muted on paper | 5.2 : 1 | AA (was 4.3 : 1 — darkened in review) |
| Dark: ink on paper / sheet | 14.1 / 13.1 : 1 | AAA |
| Dark: green on sheet | 8.3 : 1 | AAA |
| Dark: rust on paper | 8.0 : 1 | AAA |

Every text pairing clears AA; body text clears AAA by a wide margin.

## Typography

Three voices, system stacks only (offline, no webfonts):

- **Serif display** (Georgia → Iowan Old Style → Palatino) for headings, the
  wordmark, big numbers, and the goal textarea. Writing a goal in serif at
  17px feels like writing in a notebook, not filling a form. Italic serif is
  the asides voice: tagline, margin notes, "why it is in".
- **Clean sans** (system UI stack) for interface text — labels in tracked
  small caps, lists, tables. This is the Google Docs half of the brief:
  calm, legible, unshowy.
- **Mono** for anything that must be exact: paths, citations, checksums,
  commands. Mono is a promise that a string can be copied verbatim.

Hierarchy is carried by size, weight and the serif/sans contrast — not by
colour. Numbers use tabular figures so ledgers and audit columns line up.

## Layout: crafted complexity, not clutter

Abdullah asked for design that reads as human, good, and *a bit complex* —
the complexity of a considered document, not of a dashboard. Where it lives:

- **Numbered sections with hanging rust numerals** (1. goal, 2. package,
  3. audit; the website runs 1–8 with a contents list and dotted leaders,
  like the front of a notebook).
- **A red margin line** down the app sheet, offset from the text column.
- **Double rules** (the old book-typography `3px double`) under mastheads
  and over the ledger.
- **The index as a ledger**: dotted leader rows, serif figures, em-dash
  root list — data density where it helps, no stat cards.
- **Real density in results**: token meter with 10% tick marks, manifest
  line (session, delta, checksum), numbered evidence with score bars and
  "why it is in", omitted list with reasons, audit table.
- **Small human details**: a palette colophon in the app footer
  ("paper · ink · clothbound green · pencil rust"), a drop cap and §
  ornament on the website, budget hints that change with the number
  ("Very tight. Only the strongest passages survive…"), copy that admits
  limits in the same voice as it makes claims.
- **Micro-interactions**: buttons press down 1px, document rows gain a green
  margin tick on hover, the goal box gets a soft green focus ring, the
  meter animates. All disabled under `prefers-reduced-motion`.

What was deliberately refused: gradients, glassmorphism, floating cards,
emoji icons, a hero with three feature cards, invented testimonials or
logos, and any claim about how the software was made.

## The app (`ui/index.html`)

Single self-contained file, no external assets. Wired to the daemon API
exactly as specified: status, documents, search, index, goal, export,
audit. Core flow on one sheet: ledger + documents (pin/exclude) in the left
rail; goal → budget/model/session → package with meter, manifest, session
delta, evidence, omitted, copy/download; audit trail below.

**Preview honesty**: if `/api/status` does not answer, the page shows sample
data under a rust **PREVIEW** banner, the daemon indicator reads "Preview —
no daemon", the ledger subhead says the figures are samples, the sample
package labels itself, and indexing refuses with an explanation. It is
impossible to mistake the preview for a live index. (`#package` and `#dark`
URL fragments auto-run the sample goal / force dark, for design review.)

Keyboard: visible focus rings everywhere, Ctrl/Cmd+Enter submits the goal,
pin/exclude are real toggle buttons with `aria-pressed`, the meter is a
labelled progressbar. Responsive down to 360px and verified there (see
"Responsive pass" below): the rail stacks below the sheet, controls go
single-column, the audit table sheds columns.

Dark mode: warm dark, toggle in the masthead, respects
`prefers-color-scheme` first, remembered in `localStorage`.

## The website (`docs/index.html` + `.nojekyll`)

One left-aligned editorial column (780px), numbered sections, contents list.
Plain-words explanation, the three-step loop as a ruled numbered list (not
cards), real CLI and MCP snippets, a commands table, privacy stated plainly
(including the honest caveat about pasting into a cloud chat), honest limits
(token estimates, text-only, lexical ranking, young software), build
instructions (`cargo build --release`, `foldmark index/goal/serve/mcp`,
Windows note), an FAQ in `<details>`, then Support (§9) and Write to us
(§10). No testimonials, no logos, no bragging. Dark mode follows the
system setting.

## Responsive pass (2026-12-18, Abdullah: "not responsive at all")

He was right about the feel, if not the letter: a programmatic audit found
no page-level horizontal overflow at 360/390/430px, but the website nav
wrapped mid-phrase ("How it / works", "Get / it"), contents links were
18px tap targets, pin/exclude were 25px, and the commands table squeezed
its second column off-screen. A shrunk desktop, exactly as charged.
The fix treats the phone as its own edition of the same document:

- **Mastheads reorganise, not shrink.** Website: wordmark row, then the nav
  on its own ruled row (five items — Privacy lives in Contents so Support
  fits on one line at 360px), each link a 44px target, never wrapping
  mid-phrase. App: wordmark + version + Dark on one row, daemon status on
  its own row beneath.
- **Actions go full-width** (54px on the site, 52px in the app): Build /
  See how it works, Prepare the package, Copy / Download, both complaints
  buttons. A thumb should not have to aim.
- **Type stays readable without zooming**: fluid `clamp()` headline,
  16.5px body on the site, 16px form fields everywhere on mobile (which
  also stops focus-zoom), `text-size-adjust:100%`.
- **Tables change form instead of clipping.** The website commands table
  becomes a ruled list on phones — command, then what it does — nothing
  hidden, no sideways swipe. The app audit table sheds Tool/Chunks/Checksum
  and fits When/Goal/Budget/Used at 360px; its wrapper still scrolls
  internally if a long goal ever forces it. Code blocks scroll inside
  their own frames, as before, at a smaller mono size.
- **Every control is a real target**: contents rows, FAQ summaries,
  pin/exclude pills, the budget slider, evidence "Read the passage",
  radio pills in the complaints form — all ≥44px tall on mobile.
  (Remaining sub-44px elements in the audit are field labels and the
  radio dots inside their 52px pills; the pill is the target.)
- App specifics: document list no longer scrolls inside itself on mobile
  (one scroll, the page's), evidence score facts drop to their own line
  instead of forcing width, the margin line retires, section numerals
  sit above their headings.

### Mobile verification

Headless Chromium (the downloaded chrome-headless-shell in `/tmp/pw`),
both files at **360, 390 and 430px**, plus 1280px desktop:

- Programmatic overflow audit (every element checked against the
  viewport, scrollable ancestors excluded): **zero overflowing elements,
  `scrollWidth == innerWidth`, at all three widths, both files.**
- Screenshots viewed at each width, including mid-page crops (commands
  table, package result, ledger/documents, support, complaints) —
  nav on one line, buttons full-width, tables readable, no cramped rows.
- Final shots in `documentation/screenshots/`: `site-mobile-360/390/430.png`,
  `site-desktop.png`, `site-complaints.png`, `ui-mobile-360/390/430.png`,
  `ui-desktop.png`, `ui-complaints.png` (complaints shots are 390px crops
  from full-height captures; the headless shell does not repaint after a
  scripted scroll, so anchor screenshots come out blank).

## Support and complaints — a letter at the back of the notebook

Customer support is the stated first priority, so it is designed like
part of the document, not bolted on: website §9 "Support — getting help"
and §10 "Write to us — complaints & feedback"; in the app, the same
"Write to us" as the sheet's last numbered section (3., renumbering to 4.
when a package appears, like the audit trail). No chat bubble, no modal,
no floating anything. Support is in the website nav and both footers.

Copy rules, kept plain and human: complaints are **checked every few
hours**, read, verified (understood and reproduced), genuine faults fixed
as soon as possible, every message answered — and no response-time
guarantee beyond "checked every few hours". §9 says what to include
(version, platform, what happened, what was expected, steps) and links
past GitHub issues so people can find existing answers.

The form, identical in both places: type (Bug / Complaint / Idea /
Question) and platform (Windows / Android / Web / Other) as large radio
pills — chosen in one tap, green-wash when selected, extending the
pin/exclude pill language; version prefilled `7.0.0` (in the app, from
`/api/status` when the daemon answers, normalised `7.0` → `7.0.0`, never
overwriting something the person typed, never from preview data);
platform gently guessed from the user agent, changeable in one tap;
what happened / what was expected / steps as roomy textareas.

Submission is honest about where the words go. Nothing is sent from the
page: the button builds
`https://github.com/abdullahhassan5147-ops/foldmark-studio/issues/new?template=complaint.yml&title=…&body=…`
(title derived as `[Type] first line…`, body as structured Markdown) and
opens GitHub for review and the final "Submit new issue" press. Directly
above the button, a rust margin note — rust doing its one job, *careful* —
says in plain words that **GitHub Issues are public, anyone can read
them, and not to include passwords, private documents or personal
details**. "Copy the text instead" is the no-GitHub fallback (same title
and body to the clipboard). Empty "what happened" is refused with a plain
sentence and focus moved to the field; a message too long for a URL
(>7,500 chars) is routed to the copy fallback rather than truncated.
Verified headlessly: filled form produces the correctly encoded URL in
both files, copy produces the same text, empty form is refused.

Known limit: whether GitHub's issue-form template (`complaint.yml`)
honours `title=`/`body=` prefill alongside `template=` depends on the
template in the repo, which is outside these files; if the form fields
ignore the prefill, the person still lands on the right template with
the copy fallback one tap away. Worth one live check once the template
exists in the repo.

## Figma

Abdullah connected Figma for this redesign, so the design also lives there
as an editable file he can tweak himself:
**"Foldmark Studio 7.0 — Design"** —
https://www.figma.com/design/R9O3xDZTYbAc645CHDZZ20

It contains a `Foldmark 7.0` variable collection (the eight palette colours,
plus `dark/*` counterparts — the starter plan allows one mode, so dark
values ship as separate variables rather than a second mode) and three
editable boards: (1) palette & type with the colour-theory rationale,
(2) the app goal sheet, (3) the website opening. Serif in Figma is
Source Serif 4, standing in for Georgia. Code remains the source of truth;
the Figma file is for seeing and adjusting.

## Self-critique — what the screenshots exposed, and what changed

Rendered with headless Chromium (the VM's bundled Chromium refuses to start
headless, so a downloaded chrome-headless-shell was used) at desktop,
mobile, package-result and dark states; screenshots in
`documentation/screenshots/`. First pass verdict: it did **not** look
AI-made — but it had real faults:

1. **Numbering gap**: the audit trail said "3." before any package existed,
   because section 2 was hidden. Fixed: audit renumbers 2 → 3 when a
   package appears.
2. **Pin/Exclude wrapped awkwardly** to a right-aligned second line. Fixed:
   they now sit on their own deliberate row under each document.
3. **Sticky sidebar taller than the viewport** would have hidden search.
   Fixed: sidebar no longer sticks.
4. **Dark-mode quiet buttons were nearly invisible** — a CSS specificity bug
   (`html[data-theme] .btn` beat `.btn.quiet`). Fixed and re-shot.
5. **Muted text failed AA** at 4.3:1. Darkened `#7a7163` → `#6f6455`
   (5.2:1) in both files.
6. **Too plain in places** against Abdullah's "a bit complex" direction.
   Enriched: double rules, meter ticks, evidence score bars, hover margin
   ticks, italic-green headline accents, palette colophon, website drop
   cap and § ornament — detail that rewards looking, without adding noise.

Remaining honest weaknesses:

- The sample package uses 1,854 of 8,000 tokens, so the meter looks
  under-filled in preview. That is the product's actual philosophy
  (ceiling, not target) and the copy says so — but a first-time viewer may
  read it as "not working". Worth Abdullah's eye.
- Georgia is doing a lot of work; on systems without it (some Linux), the
  serif falls back to a plainer face and the character softens.
- The app assumes the daemon serves it same-origin; opened as a file it is
  preview-only by design.
- CLI flags on the website (`--budget`) follow the 6.0 conventions; if the
  7.0 CLI spells anything differently, the snippets need a matching pass.

## 9.0 quality pass (2026-12-19, screenshot-reviewed)

The 9.0 surfaces (modes, tiers, proof receipt, Urdu RTL) inherited the
7.0 material above — same warm analogous base, clothbound green as the
only cool signal, pencil rust rationed to margin notes. This pass was
CSS-only (no IDs, JS or copy changed; verified byte-identical outside
`<style>`) and was driven by headless-Chromium renders of the app, site
and demo at 360/390/430/1280px, light and dark, plus Urdu RTL. Final
renders: `documentation/screenshots/9.0-*.png`. Overflow audit: zero
overflowing elements, `scrollWidth == innerWidth`, every width, every
surface. `node packaging/demo-regression.mjs` passes.

What the screenshots exposed, and what changed:

1. **Phone mastheads wrapped by accident** — the site nav orphaned "FAQ"
   and stranded the Urdu pill on its own row; the app dropped "Dark"
   below the wordmark. Now each breaks on purpose: wordmark row
   (wordmark, version, language/theme), then a ruled index row — the
   site nav as a three-column contents grid (two even rows), the demo
   nav two-by-two, the daemon line on its own row in the app. All
   targets stay ≥44px.
2. **Site/demo masthead padding** was overridden by shorthand, so the
   wordmark sat flush to the phone's edge and 28px left of the text
   column on desktop. Aligned to the column; desktop nav tightened
   slightly so the language pill stays on the row.
3. **Tier pack-status stamps** wrapped to two lines inside their pills
   on desktop, making the three cards uneven. The stamp now sits on its
   own line under the tier name, identical on each card — a library
   stamp, not a badge. The selected tier and mode also gain a 3px green
   spine (inset, mirrored in RTL), echoing the sheet's margin line:
   green still means exactly one thing, *this is the chosen/verified
   one*.
4. **Mode buttons** went 2 + 1 cramped on phones; Goal, the main mode,
   now takes the full second row deliberately.
5. **Anchor-buttons were underlined** like text links, and site/demo
   buttons underlined on hover. Buttons are buttons: hover deepens the
   green instead (Material-style state change, no decoration).
6. **Proof receipt** fifth cell (Engine) hung as a wide orphan; the
   grid is now a deliberate 3 + 2 on desktop, 2 + 2 + full-width on
   phone.
7. **Model-profile select** clipped mid-word ("8% margir"); it now
   ellipsises cleanly with chevron room.
8. **Typography rhythm**: headings `text-wrap:balance`, body
   `text-wrap:pretty`, label tracking eased (.14em → .12em), contents
   numerals given a fixed measure so 1. and 10. align, drop cap
   re-seated, focus rings gain a soft green-wash halo (still 2px solid
   green, visible in both themes).

Refused, as before: gradients (meter ticks aside), glassmorphism,
emoji icons, floating cards, hero-plus-three-features. The Figma file
above still shows the 7.0 boards; code is the source of truth and the
9.0 renders in `documentation/screenshots/` are the current reference.
