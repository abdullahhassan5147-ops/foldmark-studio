# Foldmark browser bookmarklet

Capture a web page (or just the part you selected) as Markdown that Foldmark
can index alongside your own files — so a goal package can cite it later.
9.0 update: falls back to the page's meta description when nothing is
selected, and stamps an estimated token count in the header. Still
clipboard-only, still no login scraping: it reads only what you selected
(or the public meta description) on the page you are looking at.

## Install

1. Show your browser's bookmarks bar (`Ctrl+Shift+B` in Chrome/Edge/Firefox).
2. Add a new bookmark named **Save to Foldmark**.
3. Paste this whole line as its URL/address:

```
javascript:%28function%20%28%29%20%7B%0A%20%20var%20sel%20%3D%20String%28window.getSelection%20%3F%20window.getSelection%28%29%20%3A%20%27%27%29.trim%28%29%3B%0A%20%20var%20title%20%3D%20%28document.title%20%7C%7C%20%27Untitled%20page%27%29.trim%28%29%3B%0A%20%20var%20desc%20%3D%20%28document.querySelector%28%27meta%5Bname%3D%22description%22%5D%27%29%20%7C%7C%20%7B%7D%29.content%20%7C%7C%20%27%27%3B%0A%20%20var%20body%20%3D%20sel%20%7C%7C%20desc.trim%28%29%3B%0A%20%20var%20est%20%3D%20Math.ceil%28body.length%20%2F%204%29%3B%0A%20%20var%20md%20%3D%20%27%23%20%27%20%2B%20title%20%2B%20%27%5Cn%5Cn%27%20%2B%0A%20%20%20%20%27-%20Source%3A%20%27%20%2B%20location.href%20%2B%20%27%5Cn%27%20%2B%0A%20%20%20%20%27-%20Captured%3A%20%27%20%2B%20new%20Date%28%29.toISOString%28%29.slice%280%2C%2010%29%20%2B%20%27%5Cn%27%20%2B%0A%20%20%20%20%27-%20Captured%20with%3A%20Foldmark%20bookmarklet%209.0%5Cn%27%20%2B%0A%20%20%20%20%27-%20Estimated%20tokens%3A%20~%27%20%2B%20est%20%2B%20%27%20%28estimate%29%5Cn%5Cn%27%20%2B%0A%20%20%20%20%28body%20%3F%20body%20%2B%20%27%5Cn%27%20%3A%20%27%28No%20text%20was%20selected%20%E2%80%94%20add%20your%20notes%20here.%29%5Cn%27%29%3B%0A%20%20function%20done%28%29%20%7B%20alert%28%27Foldmark%3A%20copied%20as%20Markdown%20%28~%27%20%2B%20est%20%2B%20%27%20tokens%29.%20Save%20it%20as%20a%20.md%20file%20in%20an%20indexed%20folder%2C%20then%20run%3A%20foldmark%20index%20%3Cfolder%3E%27%29%3B%20%7D%0A%20%20if%20%28navigator.clipboard%20%26%26%20navigator.clipboard.writeText%29%20%7B%0A%20%20%20%20navigator.clipboard.writeText%28md%29.then%28done%2C%20function%20%28%29%20%7B%20window.prompt%28%27Copy%20this%20Markdown%3A%27%2C%20md%29%3B%20%7D%29%3B%0A%20%20%7D%20else%20%7B%0A%20%20%20%20window.prompt%28%27Copy%20this%20Markdown%3A%27%2C%20md%29%3B%0A%20%20%7D%0A%7D%29%28%29%3B
```

## Use

1. On any page, optionally select the text you care about.
2. Click **Save to Foldmark**. It copies Markdown like:

   ```markdown
   # Page title

   - Source: https://example.com/article
   - Captured: 2026-12-18
   - Captured with: Foldmark bookmarklet 9.0
   - Estimated tokens: ~42 (estimate)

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
- It captures the **title, URL, date, estimated tokens and your selection**
  (or the meta description if nothing is selected) — not the whole page,
  and never anything behind a login that you did not select yourself. Select the relevant part; that is also better for your token budget.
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
  var desc = (document.querySelector('meta[name="description"]') || {}).content || '';
  var body = sel || desc.trim();
  var est = Math.ceil(body.length / 4);
  var md = '# ' + title + '

' +
    '- Source: ' + location.href + '
' +
    '- Captured: ' + new Date().toISOString().slice(0, 10) + '
' +
    '- Captured with: Foldmark bookmarklet 9.0
' +
    '- Estimated tokens: ~' + est + ' (estimate)

' +
    (body ? body + '
' : '(No text was selected — add your notes here.)
');
  function done() { alert('Foldmark: copied as Markdown (~' + est + ' tokens). Save it as a .md file in an indexed folder, then run: foldmark index <folder>'); }
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(md).then(done, function () { window.prompt('Copy this Markdown:', md); });
  } else {
    window.prompt('Copy this Markdown:', md);
  }
})();
```
