#!/usr/bin/env python3
"""Build foldmark-multilingual-l12.fmpack from pinned upstream files.

Model: sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2
(Apache-2.0, 12 layers x 384 hidden, XLM-R SentencePiece unigram
vocab 250,037). The full int8 pack would be ~118 MB because the
embedding matrix alone is 250k x 384. This converter prunes the
vocabulary to Latin + Arabic/Urdu scripts (the scripts Foldmark's
users write), keeping every Arabic-script token and the highest-
scoring Latin tokens, which brings the pack to roughly a third of
that size. Pruning is reported, the kept scripts are written into
the pack manifest, and tokens outside them degrade to <unk> at
runtime — stated plainly, never hidden.

Usage: make-multilingual-pack.py model.safetensors tokenizer.json out.fmpack
Requires numpy. Deterministic: same inputs -> same pack bytes.
"""
import hashlib, json, struct, sys
import numpy as np

PIN_MODEL = "eaa086f0ffee582aeb45b36e34cdd1fe2d6de2bef61f8a559a1bbc9bd955917b"
PIN_TOKENIZER = "2c3387be76557bd40970cec13153b3bbf80407865484b209e655e5e4729076b8"
MODEL_ID = "paraphrase-multilingual-minilm-l12-v2-pruned-int8"
LATIN_KEEP = 33000

def sha(b): return hashlib.sha256(b).hexdigest()

def is_arabic(tok):
    return any(0x600 <= ord(c) <= 0x6FF or 0x750 <= ord(c) <= 0x77F
               or 0x8A0 <= ord(c) <= 0x8FF or 0xFB50 <= ord(c) <= 0xFDFF
               or 0xFE70 <= ord(c) <= 0xFEFF for c in tok)

def is_latin(tok):
    return all(ord(c) < 0x250 or c == "\u2581" or 0x2000 <= ord(c) <= 0x22FF
               for c in tok)

def main():
    model_path, tok_path, out_path = sys.argv[1], sys.argv[2], sys.argv[3]
    model = open(model_path, "rb").read()
    tok_raw = open(tok_path, "rb").read()
    if sha(model) != PIN_MODEL:
        sys.exit(f"model.safetensors sha256 mismatch: {sha(model)} != pinned {PIN_MODEL}")
    if sha(tok_raw) != PIN_TOKENIZER:
        sys.exit(f"tokenizer.json sha256 mismatch: {sha(tok_raw)} != pinned {PIN_TOKENIZER}")
    tok = json.loads(tok_raw)
    vocab = tok["model"]["vocab"]  # [[token, score], ...] id = index
    assert tok["model"]["type"] == "Unigram", tok["model"]["type"]

    keep = set(range(4))  # <s> <pad> </s> <unk>
    arabic = [i for i, (t, s) in enumerate(vocab) if is_arabic(t)]
    keep.update(arabic)
    latin = sorted(((s, i) for i, (t, s) in enumerate(vocab)
                    if is_latin(t) and not is_arabic(t)), reverse=True)
    keep.update(i for s, i in latin[:LATIN_KEEP])
    # every short ASCII token (digits, punctuation, short subwords)
    keep.update(i for i, (t, s) in enumerate(vocab)
                if len(t) <= 3 and all(ord(c) < 128 or c == "\u2581" for c in t))
    kept_ids = sorted(keep)
    remap = {old: new for new, old in enumerate(kept_ids)}
    print(f"vocab {len(vocab)} -> kept {len(kept_ids)} "
          f"(arabic-script {len(arabic)}, latin top {LATIN_KEEP} + short ascii)")

    hlen = struct.unpack("<Q", model[:8])[0]
    header = json.loads(model[8:8 + hlen])
    base = 8 + hlen
    tensors = {}
    for name, meta in header.items():
        if name == "__metadata__" or meta["dtype"] != "F32":
            continue
        s, e = meta["data_offsets"]
        tensors[name] = np.frombuffer(model[base + s:base + e],
                                      dtype="<f4").reshape(meta["shape"]).copy()
    emb = tensors["embeddings.word_embeddings.weight"]
    assert emb.shape == (250037, 384), emb.shape
    assert tensors["encoder.layer.11.output.dense.weight"].shape == (384, 1536)
    tensors["embeddings.word_embeddings.weight"] = emb[kept_ids]

    # tokenizer section: one line per kept token: score \t token
    # (pack-local id = line number; specials stay 0..3)
    tok_lines = []
    for old in kept_ids:
        t, s = vocab[old]
        assert "\t" not in t and "\n" not in t
        tok_lines.append(f"{s:.6f}\t{t}")
    tok_section = ("\n".join(tok_lines) + "\n").encode("utf-8")

    manifest = (
        "foldmark-pack-manifest = 2\n"
        f"model_id = {MODEL_ID}\n"
        "file = foldmark-multilingual-l12.fmpack\n"
        "license = Apache-2.0\n"
        "dim = 384\n"
        "layers = 12\n"
        "tokenizer = sentencepiece-unigram\n"
        f"vocab_size = {len(kept_ids)}\n"
        f"vocab_pruned_from = {len(vocab)}\n"
        "kept_scripts = latin,arabic-urdu,digits,punctuation\n"
        f"source_model_sha256 = {PIN_MODEL}\n"
        f"source_tokenizer_sha256 = {PIN_TOKENIZER}\n"
        "quantization = int8-per-row\n"
    )
    out = bytearray()
    out += b"FMPACK1\n"
    out += struct.pack("<I", len(manifest)) + manifest.encode()
    out += struct.pack("<I", len(tok_section)) + tok_section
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
