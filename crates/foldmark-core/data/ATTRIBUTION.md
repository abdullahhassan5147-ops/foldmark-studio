# Embedded BPE merge tables — attribution

`cl100k.bpe.z` and `o200k.bpe.z` are zlib-compressed serializations
(rank-ordered, length-prefixed token bytes) of the cl100k_base and
o200k_base byte-pair-encoding merge ranks published by OpenAI in the
tiktoken project (https://github.com/openai/tiktoken), which is
released under the MIT License. They are embedded so Foldmark can
count GPT-family tokens exactly, offline. Sizes: cl100k 456,277 bytes
compressed (100,256 tokens), o200k 1,049,315 bytes compressed
(199,998 tokens). No other tiktoken code is used; the encoder and
pre-tokenizer in `src/tokens.rs` are Foldmark's own.

Verify licence text before public release and ship the MIT notice
with distributions that include these tables.
