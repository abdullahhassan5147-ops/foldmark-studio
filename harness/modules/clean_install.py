"""Thin harness module: clean_install. check(ctx)->{pass:True|False|None(SKIP),detail}"""

def check(ctx):
    return {'pass':None,'detail':'SKIP clean-machine install owed on Latitude; VM binary exists='+str(ctx["bin"].exists())}

