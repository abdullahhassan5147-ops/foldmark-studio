"""Thin harness module: distribution_pins. check(ctx)->{pass:True|False|None(SKIP),detail}"""

import json,pathlib
def check(ctx):
    bad=[]
    for p in ctx['root'].rglob('*.json'):
        if 'target' in p.parts or 'harness' in p.parts: continue
        try: t=p.read_text(errors='replace')
        except: continue
        if 'REPLACE_ME' in t or '"sha256": null' in t: bad.append(str(p.relative_to(ctx['root'])))
    return {'pass':not bad,'detail':f'unfilled pins: {bad[:5] or "none"}'}

