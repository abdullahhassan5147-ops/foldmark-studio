# Images and diagrams (10.0)

```bash
foldmark image diagram.png [--model-profile claude] [--json]
foldmark image diagram.png --write-resized diagram-small.png
```

`foldmark image` reports dimensions/format/size, embedded metadata text
(PNG tEXt/iTXt, JPEG comments), and per-model vision-token **estimates**
with their formulas: GPT tiling (published model), Claude ~(w×h)/750 after
a 1568 cap, Gemini 258 per 768×768 tile. These are estimates — providers do
not publish exact vision tokenizers — and the output says so. Resize
options (2048/1568/1024/768 long side) show the token cost of each; the
recommendation is the smallest option keeping the long side ≥1024 so
diagram text stays readable. OCR/metadata text token cost is shown beside
the vision cost; text is usually far cheaper.

Honest limit: Foldmark core has no image codec, so `--write-resized` does
not rewrite pixels. It writes a `<out>.foldmark-plan.md` sidecar with the
exact target dimensions and says so. Resize with any image tool, then
re-run the plan to verify.

Diagrams are indexed by their words: SVG `<title>`/`<desc>`/`<text>`,
Mermaid, DOT/Graphviz and PlantUML sources (styling directives filtered).
A flow diagram's labels and edges become searchable, citable evidence.
