"""Thin harness module: fuzz_property. check(ctx)->{pass:True|False|None(SKIP),detail}"""

import random, subprocess, os
def check(ctx):
    rng=random.Random(42); home=ctx['work']/'fz'; home.mkdir(exist_ok=True)
    for i in range(30):
        data=bytes(rng.randrange(256) for _ in range(rng.randrange(0,4000)))
        p=ctx['work']/f'fz{i}.bin'; p.write_bytes(data)
        rc,out,err=ctx['run'](['convert',str(p),'--json'],home,timeout=20)
        if rc==-99 or 'panicked' in err: return {'pass':False,'detail':f'case {i} rc={rc} {err[:120]}'}
    return {'pass':True,'detail':'30 random binary converts, no panic/hang'}

