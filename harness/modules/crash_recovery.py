"""Thin harness module: crash_recovery. check(ctx)->{pass:True|False|None(SKIP),detail}"""

def check(ctx):
    home=ctx['work']/'cr'; home.mkdir(exist_ok=True)
    (home/'index.fm9').write_bytes(b'garbage')
    rc,out,err=ctx['run'](['search','alpha','--json'],home)
    return {'pass':rc!=0 and 'incomplete' in out,'detail':f'corrupt index loud rc={rc}'}

