# Foldmark browser bookmarklet

Capture a web page (or just the part you selected) as Markdown that Foldmark
can index alongside your own files — so a goal package can cite it later.

## Install

1. Show your browser's bookmarks bar (`Ctrl+Shift+B` in Chrome/Edge/Firefox).
2. Add a new bookmark named **Save to Foldmark**.
3. Paste this whole line as its URL/address:

```
javascript:(function%20()%20{%20var%20sel%20=%20String(window.getSelection%20%3F%20window.getSelection()%20:%20'').trim();%20var%20title%20=%20(document.title%20||%20'Untitled%20page').trim();%20var%20md%20=%20'%23%20'%20+%20title%20+%20'%5Cn%5Cn'%20+%20'-%20Source:%20'%20+%20location.href%20+%20'%5Cn'%20+%20'-%20Captured:%20'%20+%20new%20Date().toISOString().slice(0,10)%20+%20'%5Cn'%20+%20'-%20Captured%20with:%20Foldmark%20bookmarklet%5Cn%5Cn'%20+%20(sel%20%3F%20sel%20+%20'%5Cn'%20:%20'(No%20text%20was%20selected%20%E2%80%94%20add%20your%20notes%20here.)%5Cn');%20function%20done()%20{%20alert('Foldmark:%20copied%20as%20Markdown.%20Save%20it%20as%20a%20.md%20file%20in%20an%20indexed%20folder,%20then%20run:%20foldmark%20index%20%3Cfolder%3E');%20}%20if%20(navigator.clipboard%20&&%20navigator.clipboard.writeText)%20{%20navigator.clipboard.writeText(md).then(done,%20function%20()%20{%20window.prompt('Copy%20this%20Markdown:',%20md);%20});%20}%20else%20{%20window.prompt('Copy%20this%20Markdown:',%20md);%20}%20})%3B
```

## Use

1. On any page, optionally select the text you care about.
2. Click **Save to Foldmark**. It copies Markdown like:

   ```markdown
   # Page title

   - Source: https://example.com/article
   - Captured: 2026-12-18
   - Captured with: Foldmark bookmarklet

   <your selected text>
   ```

3. Paste it into a `.md` file inside a folder Foldmark indexes
   (e.g. `notes/web/article-name.md`), then re-index:
   `foldmark index notes` (incremental — only the new file is processed).
   The daemon's watcher also picks it up automatically if the folder is
   being served.

## Honest scope

- **Clipboard only.** A bookmarklet cannot write files or talk to the local
  Foldmark daemon — browsers deliberately prevent that. You paste and save
  the file yourself; that one manual step is the price of no extension, no
  permissions and no network.
- It captures the **title, URL, date and your selection** — not the whole
  page. Select the relevant part; that is also better for your token budget.
  With no selection you get a header stub to add notes to.
- Some sites with strict content-security policies, and browser-internal
  pages (`chrome://`, the new-tab page), block bookmarklets entirely. If
  nothing happens, that is why. If clipboard access is denied, the
  bookmarklet falls back to a prompt you can copy from manually.
- Nothing is uploaded anywhere. The script runs in the page you are on and
  only touches your clipboard.

## Source (readable)

The bookmark above is exactly this, URL-encoded — audit it before trusting it:

```js
(function () {
  var sel = String(window.getSelection ? window.getSelection() : '').trim();
  var title = (document.title || 'Untitled page').trim();
  var md = '# ' + title + '\n\n' +
    '- Source: ' + location.href + '\n' +
    '- Captured: ' + new Date().toISOString().slice(0, 10) + '\n' +
    '- Captured with: Foldmark bookmarklet\n\n' +
    (sel ? sel + '\n' : '(No text was selected — add your notes here.)\n');
  function done() { alert('Foldmark: copied as Markdown. Save it as a .md file in an indexed folder, then run: foldmark index <folder>'); }
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(md).then(done, function () { window.prompt('Copy this Markdown:', md); });
  } else {
    window.prompt('Copy this Markdown:', md);
  }
})();
```
