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

## V0.2 revised evidence contract

`python -m unittest discover -s benchmarks -p test_protocol.py -v` checks the platform-independent pressure guard, process-churn accounting, sample statistics and loopback fixture contract. These tests are not Windows GUI/performance evidence.

On an isolated, authorized test desktop use the explicit low-end mode:

```powershell
python benchmarks/run.py Balanced 5 0 1 3 5 --low-end
python benchmarks/run.py "Office Lite" 5 0 1 3 5 --low-end
python benchmarks/run.py "Office Lite" 5 10 --low-end
```

The ascending tab plan is limited to 10 on low-end hosts, even if a test machine has more RAM. An adaptive reserve is the greater of 768 MiB, 20% of physical RAM, and 25% of observed idle available RAM. A second stop threshold preserves 512 MiB of system commit headroom. The legacy large-host reserve remains 3 GiB. Guard checks occur before launch, while waiting for the synthetic DOM marker, and throughout steady-state sampling; an interruption records ABORTED_RESOURCE_PRESSURE rather than a passing run. This is not a paging or latency guarantee: stop manually if input is sluggish, paging persists, or the machine is used for work. Native short trials measure a fresh shell or sequential open; the peer launch with URL arguments is separately labelled batch restore. **Do not compare the two as equivalent load latency.** A loopback-only DOMContentLoaded marker is required from both engines; it is not first paint, frame timing, or a full interactive site check. The native harness additionally checks the native title/completion control; changing that control requires updating the harness. A fresh profile is not cold OS disk cache. Alternate application order manually across runs and save separate raw output sets.

The default settle period is now 5 seconds and the steady window is 15 seconds (configurable via NEXORA_SETTLE_SECONDS and NEXORA_STEADY_SECONDS). Samples every ~2 seconds store private resident estimate/USS, private commit, I/O and total faults, system available/commit, per-process PID and creation time, observed coverage, and CPU time across the attributable tree. Explicit profile paths are used only for process matching and are not written to logs. CPU deltas are null if process identities churn or counters are missing. Shared or detached processes without the profile argument may remain unaccounted for; the script never asserts a complete Runtime-wide total. Hard fault and per-tab resource values remain unavailable. Medians and nearest-rank p95 include N, with small-N p95 flagged. The guard does not change policy, pagefile, services or browser settings. Longer soak remains separate; COMPLETE_SAMPLING_ONLY is not full functional acceptance.

Comparison paths support Chrome/Yandex as well as Opera/Edge, with explicit `--binary` for the installed, trusted executable. If a browser of the same executable name is already running, the benchmark stops: it must never forward synthetic URLs to a personal session or close another process. No external accounts, sites or profiles are used. Exact browser path, newly created process and test profile are required before closing a test window. If ownership is unverified, the test stops and leaves the temporary profile alone. Comparison measurements and low-end validation remain NOT_RUN until Windows tests produce raw results.

For physical low-end testing, run the read-only collector only with authorization; it records visible/available RAM at collection, OS build/revision, system disk bus/size, media type only with a matched disk, GPU and Runtime/DPI. No serials, system user, network identifiers, product keys or document scans are exported.
