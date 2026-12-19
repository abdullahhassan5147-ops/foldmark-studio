"""Thin harness module: docs_claim. check(ctx)->{pass:True|False|None(SKIP),detail}"""

import re,pathlib
def check(ctx):
    bad=[]
    for p in [ctx['root']/'README.md']:
        t=p.read_text(errors='replace')
        for pat in [r'100% preservation',r'never loses',r'guaranteed']:
            if any('not a' not in t[max(0,m.start()-20):m.start()].lower() for m in re.finditer(pat,t,re.I)): bad.append(pat)
    return {'pass':not bad,'detail':f'unbacked claim patterns in README: {bad or "none"}'}

