"""Thin harness module: benchmark_regression. check(ctx)->{pass:True|False|None(SKIP),detail}"""

import time
def check(ctx):
    home=ctx['work']/'bm'; home.mkdir(exist_ok=True)
    p=ctx['work']/'bm.md'; p.write_text('# T\n'+'alpha beta gamma dose 5 mg. '*2000)
    t=time.time(); rc,out,err=ctx['run'](['optimize',str(p),'--budget','500','--json'],home,timeout=60); dt=time.time()-t
    return {'pass':rc==0 and dt<30,'detail':f'optimize 2000 reps {dt:.2f}s rc={rc} (VM timing, not Latitude proof)'}

