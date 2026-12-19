# Foldmark Studio 10.2.1 — Convert completeness fix

Patch release fixing defects reproduced on a real low-end laptop:

- **Convert completeness:** fit decisions now use the same model-profile
  token counter as final package enforcement, including citation,
  header/receipt, and omitted-list overhead. A package that claims
  "preserved complete" now contains every chunk, omits nothing, and
  truncates nothing; otherwise it plainly says CONVERSION OVER BUDGET
  and names the budget needed for a complete conversion.
- **Silent zero-index:** indexing a nonexistent path is now a loud
  error (CLI exit 1, MCP error, core `IndexStats.error`), never a
  silent zero-document success.
- **`--out` with `--json`:** convert, optimize, and goal now write the
  output file AND print JSON; previously the file was silently skipped.
- **Token estimator consistency:** evidence/omitted token counts and
  budget accounting use the receipt's model-profile counter, not the
  cheap internal estimator.

Known limits unchanged: installer unsigned (SmartScreen), Android
debug-signed sideload, self-authored eval set.
