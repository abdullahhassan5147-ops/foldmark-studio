"""Thin harness module: deps_audit. check(ctx)->{pass:True|False|None(SKIP),detail}"""

def check(ctx):
    lock=(ctx['root']/'Cargo.lock').read_text(errors='replace')
    pkgs=lock.count('[[package]]')
    return {'pass':pkgs<=60,'detail':f'{pkgs} packages in Cargo.lock (growth gate 60; zip/flate2/wasm-bindgen present); licence/vuln audit needs cargo-deny/audit if deps grow'}

