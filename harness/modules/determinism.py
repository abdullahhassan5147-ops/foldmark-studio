"""Thin harness module: determinism. check(ctx)->{pass:True|False|None(SKIP),detail}"""

def check(ctx):
    home=ctx['work']/'det'; home.mkdir(exist_ok=True)
    p=ctx['work']/'det.md'; p.write_text('# A\nalpha dose 3 mg beta gamma delta epsilon zeta eta theta\n'*50)
    outs=[]
    for _ in range(2):
        rc,out,err=ctx['run'](['optimize',str(p),'--budget','200','--json'],home); outs.append(out)
    return {'pass':outs[0]==outs[1],'detail':'optimize twice byte-identical='+str(outs[0]==outs[1])}

