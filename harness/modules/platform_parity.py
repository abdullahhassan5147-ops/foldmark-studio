"""Thin harness module: platform_parity. check(ctx)->{pass:True|False|None(SKIP),detail}"""

import subprocess,pathlib,json
def check(ctx):
    wasm=ctx['root']/'target/wasm32-unknown-unknown/release/foldmark_wasm.wasm'
    if not wasm.exists(): return {'pass':None,'detail':'SKIP wasm not built'}
    script=ctx['root']/'harness/modules/wasm_parity.mjs'
    r=subprocess.run(['node',str(script),str(wasm)],capture_output=True,text=True,timeout=60)
    return {'pass':r.returncode==0,'detail':(r.stdout+r.stderr).strip()[:300]}

