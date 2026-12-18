#!/usr/bin/env python3
"""Build the Foldmark MiniLM smart pack (.fmpack) from the official
sentence-transformers/all-MiniLM-L6-v2 safetensors + vocab.txt.

Apache-2.0 model. Source files are verified against pinned SHA-256
hashes before conversion; 2-D weight matrices are quantized per-row
int8, 1-D tensors stay f32. Output is deterministic for identical
inputs. Usage: make-minilm-pack.py model.safetensors vocab.txt out.fmpack
"""
import hashlib, json, struct, sys
import numpy as np

PIN_MODEL = "53aa51172d142c89d9012cce15ae4d6cc0ca6895895114379cacb4fab128d9db"
PIN_VOCAB = "07eced375cec144d27c900241f3e339478dec958f92fddbc551f295c992038a3"
MODEL_ID = "all-minilm-l6-v2-int8"

def sha(b): return hashlib.sha256(b).hexdigest()

def main():
    model_path, vocab_path, out_path = sys.argv[1:4]
    model = open(model_path, "rb").read()
    vocab = open(vocab_path, "rb").read()
    if sha(model) != PIN_MODEL:
        sys.exit(f"model.safetensors sha256 mismatch: {sha(model)} != pinned {PIN_MODEL}")
    if sha(vocab) != PIN_VOCAB:
        sys.exit(f"vocab.txt sha256 mismatch: {sha(vocab)} != pinned {PIN_VOCAB}")
    hlen = struct.unpack("<Q", model[:8])[0]
    header = json.loads(model[8:8 + hlen])
    base = 8 + hlen
    tensors = {}
    for name, meta in header.items():
        if name == "__metadata__" or meta["dtype"] != "F32":
            continue  # e.g. embeddings.position_ids (I64, regenerated)
        s, e = meta["data_offsets"]
        arr = np.frombuffer(model[base + s:base + e], dtype="<f4").reshape(meta["shape"])
        tensors[name] = arr
    # sanity: BERT MiniLM-L6-H384
    assert tensors["embeddings.word_embeddings.weight"].shape == (30522, 384)
    assert tensors["encoder.layer.5.output.dense.weight"].shape == (384, 1536)

    out = bytearray()
    manifest = (
        "foldmark-pack-manifest = 1\n"
        f"model_id = {MODEL_ID}\n"
        "file = foldmark-minilm-l6-v2.fmpack\n"
        "license = Apache-2.0\n"
        "dim = 384\n"
        f"source_model_sha256 = {PIN_MODEL}\n"
        f"source_vocab_sha256 = {PIN_VOCAB}\n"
        "quantization = int8-per-row\n"
    )
    out += b"FMPACK1\n"
    out += struct.pack("<I", len(manifest)) + manifest.encode()
    out += struct.pack("<I", len(vocab)) + vocab
    names = sorted(tensors)
    out += struct.pack("<I", len(names))
    for name in names:
        arr = tensors[name]
        nb = name.encode()
        out += struct.pack("<I", len(nb)) + nb
        out += struct.pack("<I", arr.ndim)
        for d in arr.shape:
            out += struct.pack("<I", d)
        if arr.ndim == 2:
            scale = np.maximum(np.abs(arr).max(axis=1) / 127.0, 1e-12).astype("<f4")
            q = np.clip(np.rint(arr / scale[:, None]), -127, 127).astype(np.int8)
            out += b"\x01" + scale.tobytes() + q.tobytes()
        else:
            out += b"\x00" + arr.astype("<f4").tobytes()
    open(out_path, "wb").write(out)
    print(f"wrote {out_path}: {len(out)} bytes sha256={sha(bytes(out))}")

if __name__ == "__main__":
    main()
