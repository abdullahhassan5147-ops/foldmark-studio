"""Thin harness module: ui_a11y. check(ctx)->{pass:True|False|None(SKIP),detail}"""

def check(ctx):
    ui=list(ctx['root'].glob('crates/foldmark/ui/index.html'))
    if not ui: return {'pass':None,'detail':'SKIP ui html not found'}
    t=ui[0].read_text(errors='replace')
    ok='aria-' in t and 'lang=' in t
    return {'pass':ok,'detail':f'aria present={"aria-" in t} lang present={"lang=" in t}; screenshot gate owed'}

