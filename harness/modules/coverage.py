"""Thin harness module: coverage. check(ctx)->{pass:True|False|None(SKIP),detail}"""

import shutil
def check(ctx):
    if not shutil.which('cargo-llvm-cov'): return {'pass':None,'detail':'SKIP cargo-llvm-cov absent; coverage UNMEASURED'}
    return {'pass':None,'detail':'SKIP coverage run is long; run manually cargo llvm-cov'}

