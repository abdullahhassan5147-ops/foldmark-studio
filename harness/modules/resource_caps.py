"""Thin harness module: resource_caps. check(ctx)->{pass:True|False|None(SKIP),detail}"""

def check(ctx):
    home=ctx['work']/'rc'; home.mkdir(exist_ok=True)
    p=ctx['work']/'big.md'; p.write_text('word '*200000)
    rc,out,err=ctx['run'](['optimize',str(p),'--budget','200','--json'],home,timeout=60)
    return {'pass':rc in (0,4) and rc!=-99,'detail':f'1MB single-line optimize rc={rc}'}

