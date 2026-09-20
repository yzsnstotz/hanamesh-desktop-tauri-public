# Stage 0 resource metrics

Classification: `DERIVED_FROM_REAL_TAURI`.

`metrics.raw.csv` contains 60 five-second samples for each scenario. During
review, the sampler's own Python process was found in every sample because its
command line contained the isolated profile path. The raw rows remain intact.
`scripts/o4/correct_metrics.py` generated `metrics.csv` by removing that exact
one-row `app-vibe` group and subtracting it from the corresponding TOTAL.
Regression tests cover both self-exclusion and deterministic correction.

| Scenario | Samples | TOTAL RSS median | TOTAL RSS range | TOTAL CPU median | PID median |
|---|---:|---:|---:|---:|---:|
| idle-zero | 60 | 171.2 MiB | 138.8-201.9 MiB | 0.3% | 2 |
| one-session | 60 | 143.9 MiB | 120.8-190.2 MiB | 0.2% | 2 |
| five-sessions | 60 | 133.0 MiB | 127.3-188.1 MiB | 1.5% | 2 |

The decreasing RSS across scenarios reflects three sequential observation
windows, not a claim that adding sessions reduces memory. All five sessions
were blank and not running a provider process.
