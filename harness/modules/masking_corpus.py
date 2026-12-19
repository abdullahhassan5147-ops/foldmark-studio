"""Thin harness module: masking_corpus. check(ctx)->{pass:True|False|None(SKIP),detail}"""

def check(ctx):
    home=ctx['work']/'mk'; home.mkdir(exist_ok=True)
    secrets=['sk-live-1234567890abcdef','AKIAIOSFODNN7EXAMPLE','4242 4242 4242 4242']
    p=ctx['work']/'mk.md'; p.write_text('keys '+' '.join(secrets)+' end')
    rc,out,err=ctx['run'](['convert',str(p),'--json'],home)
    leaked=[s for s in secrets if s in out]
    return {'pass':not leaked,'detail':f'leaked={leaked}'}

