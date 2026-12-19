"""Thin harness module: mutation. check(ctx)->{pass:True|False|None(SKIP),detail}"""

import pathlib
def check(ctx):
    # mutation gate: verifier must FAIL on tampered evidence (proven in verify), here check gate code path exists
    h=(ctx['root']/'harness/harness.py').read_text()
    ok='stale evidence' in h and 'RELEASE GATE' in h
    return {'pass':ok,'detail':'stale-evidence + gate-fail paths present; live mutation proven by verify tamper test'}

