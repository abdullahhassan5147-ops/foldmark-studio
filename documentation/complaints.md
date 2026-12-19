# Complaints architecture

## The constraint

The website is static (GitHub Pages) and the apps are local-first. Neither
can write to Abdullah's laptop. Pretending otherwise would be dishonest,
so complaints route through a reachable inbox and are mirrored home.

## The route

```
App / Android / website complaints form
        |  (prefilled title + body, version + platform included)
        v
GitHub Issues  (abdullahhassan5147-ops/foldmark-studio, template complaint.yml)
        |  tools/complaints-sync.py  (read-only, no token needed)
        v
D:\FoldMark\complaints\  (one Markdown file per complaint + index.json)
        |
        v
Support loop: checked regularly (aim: every few hours; best-effort, not a guaranteed response time) -> verified genuine/reproducible
-> fixed ASAP -> helpful reply on the issue -> changelog entry
```

## Decisions and trade-offs

- **GitHub Issues are public.** Every form says so in plain words before
  the send button: no passwords, private documents or personal details.
  A private route (for example a form endpoint) needs an account and
  Abdullah's approval; it can replace this route later without changing
  the forms' shape.
- **Copy fallback.** People without GitHub can copy the complaint text
  and send it however they reach us.
- **Spam/abuse.** Issue template required fields, blank issues disabled,
  labels for triage, and the support loop closes spam without ceremony.
  No personal data is collected by Foldmark itself.
- **Version in every complaint.** The form prefills Foldmark version and
  platform, so reports are actionable without a round-trip.
- **Reddit.** Abdullah has offered Reddit access for reading customer
  feedback. There is no Reddit connector today, and his password must
  never be shared. Options: he signs in through the browser himself, or
  creates a Reddit API app for a custom connector. Once either exists,
  the support loop includes Reddit alongside GitHub Issues.

## The sync tool

`tools/complaints-sync.py` mirrors all issues (complaints) to
`D:\FoldMark\complaints` on Windows by default (`--out` to change),
writing `issue-NNNN.md` per complaint and an `index.json`. It only reads;
it never posts, edits or closes. Verified live against the public repo.
