# Windows QA protocol

Use a test desktop with WebView2 Evergreen. Build the GNU package with scripts/Build.ps1 or use the MSVC build. Install tests/requirements.txt in a disposable Python 3.13 environment for QA only. Run from the repository root. Start a new output directory per experiment. The scripts append to qa/*.jsonl and never submit results.

```powershell
python tests/native.py
python tests/acceptance.py
python tests/recovery.py
python tests/media.py
python tests/sites.py
python tests/retry_sites.py
python benchmarks/run.py Balanced 5 0 1 5
python benchmarks/run.py "Office Lite" 5 0 1 5
python benchmarks/run.py opera 5 1 5
python benchmarks/run.py edge 5 1 5
python benchmarks/restore.py
python benchmarks/run.py soak 30
```

The public navigation checks use clean profiles without real credentials. Do not use private portals. The recovery script stops only the renderer children of its own new QA instance and tests an invalid runtime path in another child. The media script exercises muted synthetic video and a low-gain noise context. Autoplay policy can suspend the context. UI Automation checks the native edit and buttons. Most other actions use scoped Win32 control messages.

Only on a sufficiently large, isolated machine, try `python benchmarks/run.py "Office Lite" 1 10 30 100`. A free-RAM cutoff limits this lab stress run. The cutoff is not a product requirement. On a real 4 GiB machine use the manual sequence in docs/office-qa.md instead.

## Interpretation

- One foreground tab per window. Pages are tiny, same-origin local documents with no external assets, no-store responses and identical markup except identifiers. Validate the unique requests. Compare loaded tabs with loaded tabs. A session restart with one materialized tab is a separate workload.
- Use fresh per-run directories and default runtime settings. Comparison browsers receive all URLs together. The shell opens controllers serially and waits for title and completion. Browser onboarding, ad filtering, built-in services, focus and sleep defaults may differ. These timings do not establish matched first paint or an overall winner.
- Record system commit and free memory before launch. Time to a visible HWND uses monotonic polling at about 25 ms. It is not page readiness. Do not purge OS caches. New profile and warm profile are distinct from a true cold boot.
- After observing page requests, settle for 1.5 seconds by default. Override with NEXORA_SETTLE_SECONDS for follow-up runs. Take two samples about two seconds apart. Report the last memory sample and CPU time delta divided by elapsed time and logical processor count. Check process churn and missing counters before interpreting deltas.
- psutil sums unique resident bytes (USS, an estimate of private working set), private commit, Windows process I/O bytes, total page faults and CPU time across a root and its recursive children. The tree is independent of task-manager labels. It can miss detached vendor helpers. Shared mappings are excluded from USS. Process I/O is not physical disk throughput, total faults are not hard faults, and system commit includes other activity.
- GPU snapshots in the restore run use Windows per-process GPU memory plus the largest single engine utilization sample where available. Do not sum adapter percentages. Network bytes, hard faults, frame timing and storage latency need separate instrumentation.
- Use at least five short repeats, median and min–max. Record missing results and build identifiers. Compare Opera GX 30% savings only after representative workloads, equal background policies, equivalent steady state, repeated order randomization and testing on physical office hardware.

Hypotheses for private resident memory are 60 MiB for native shell, 150 MiB across start processes, 500 MiB for one light page, 1 GiB for five, 1.5–1.8 GiB for mostly unloaded 20–30 tabs. Idle shell CPU target is under 1% of total machine capacity. These are engineering goals.
