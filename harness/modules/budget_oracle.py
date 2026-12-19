"""Thin harness module: budget_oracle. check(ctx)->{pass:True|False|None(SKIP),detail}"""

import json
def check(ctx):
    home=ctx['work']/'bo'; home.mkdir(exist_ok=True)
    doc='# Title\n'+' '.join(f'word{i} dose {i} mg alpha beta gamma.' for i in range(60))+'\n'
    p=ctx['work']/'bo.md'; p.write_text(doc)
    rc,out,err=ctx['run'](['convert',str(p),'--json'],home); T=json.loads(out)['tokens']
    rc,out,err=ctx['run'](['optimize',str(p),'--budget',str(T),'--json'],home); j=json.loads(out)
    pres=j['preservation']['preserved_pct']; upper=j['after_upper_bound']
    # BUD02 signed Abdullah 2026-12-19: margin wins; loud + numeric raise hint
    loud=bool(j.get('warnings')) and j['completeness']['status']=='incomplete'
    hint=any('raise the budget to at least' in w for w in j.get('warnings',[]))
    return {'pass':upper<=T and (pres==100 or (loud and hint)),'detail':f'BUD02 T={T} upper={upper} preserved={pres} loud={loud} hint={hint}'}

