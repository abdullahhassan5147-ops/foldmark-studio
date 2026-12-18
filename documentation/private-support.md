# Private support (10.0): local queue now, hosted endpoint by decision

Support is the first priority, and complaints can contain private detail.
Two routes exist today:

1. **Public GitHub issue** — the form warns plainly, above the send button,
   never to include passwords or private documents. Public is honest for a
   static site, but wrong for sensitive reports.
2. **Private local queue (new in 10.0)** — `foldmark support add "…"`, the
   app's "Queue privately" button, VS Code/Obsidian commands, and MCP
   `foldmark_support_add`. The message is redacted by the same secret/PII
   masker used at index time (the redacted count is stored), deduplicated,
   triaged (crash/data-loss/security → urgent), and kept in
   `support-queue.jsonl` in the data directory. `foldmark support export`
   writes a Markdown bundle the user can send through any channel they
   trust. **Nothing is transmitted by Foldmark.**

```bash
foldmark support add "crash on indexing a scanned PDF" --kind bug --platform windows
foldmark support list
foldmark support export --out support-bundle.md
foldmark support done <id>
```

## Hosted endpoint: designed, not deployed

A private inbox needs a server, and a server needs an owner, a budget, and
abuse handling. Options, with honest trade-offs:

| Option | Cost | Privacy | Work |
|---|---|---|---|
| Static form → email service (e.g. form backend) | free tier exists | third party sees reports | account + spam controls |
| GitHub private repo issues via fine-grained token | free | GitHub sees reports | token in client is extractable — unsafe |
| Small VPS endpoint (HTTPS POST, append-only store) | ~a few $/month | we control retention | patching, backups, abuse, uptime |
| Email address + local queue export | free | mail provider sees reports | none; user sends bundle manually |

Recommendation: email + local queue export now (zero infrastructure, user
controls sending); a VPS endpoint only when report volume justifies
operating it. No endpoint is deployed and no account was created for 10.0 —
that decision, and any account, is Abdullah's.
