# bench/tools

Ad-hoc checks used while calibrating MeanVC 2. They read the gitignored
`bench/reports/` payloads, so they are not part of the product build or the
mechanical gate.

- `check_meanvc_onnx_120ms.py` — compares the 120 ms DiT ONNX output against
  the PyTorch reference and reports mean/P99 latency on E-Core `[16,17]`.
- `eval_meanvc_speaker.py` — Resemblyzer cosine scores for target/source and
  the 40/120 ms conversions.

Run from the repo root after `bench/reports/meanvc2_onnx/` and
`bench/reports/meanvc2_audio/` exist.
