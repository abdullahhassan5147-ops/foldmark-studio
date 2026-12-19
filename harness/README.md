# Thin harness

Serialized, fixtures-first. One stdlib Python file: `harness.py`.

```
python3 harness/harness.py run        # fixtures -> SHA-bound evidence + heartbeat + graph
python3 harness/harness.py verify     # diff/tests/contract verifier (add --tests for cargo)
python3 harness/harness.py packet     # COUNCIL-PACKET.md (VERDICT: PENDING)
python3 harness/harness.py gate       # release gate; BLOCKED until Council APPROVE
python3 harness/harness.py latitude   # Latitude runner plan (dry-run; --host to execute plan)
python3 harness/harness.py sync       # laptop sync plan (dry-run; --dest DIR to copy+verify)
python3 harness/harness.py support    # support-queue hook check
python3 harness/harness.py retro      # append retro entry from evidence
```

Rules: evidence binds binary sha256 + source-manifest sha256; stale
evidence fails verify/gate. Claims live in CLAIM-LEDGER.md and must
cite current evidence. Scope in SCOPE-CONTRACT.md. State/residuals
in STATE.md. No push/publish from the harness, ever.
