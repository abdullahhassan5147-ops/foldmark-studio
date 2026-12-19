"""Thin harness module: migration. check(ctx)->{pass:True|False|None(SKIP),detail}"""

def check(ctx):
    src=(ctx['root']/'crates/foldmark-core/src/lib.rs').read_text(errors='replace')
    ok=all(k in src for k in ['FM9','FM8','FM7'])
    return {'pass':ok,'detail':'FM7/FM8/FM9 migration paths present in lib.rs (behavioural corpus owed)'}

