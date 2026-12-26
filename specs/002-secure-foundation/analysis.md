|Requirement|Implementation|Regression / remaining evidence|
|---|---|---|
|S1 Stale callbacks, modal sleep|unique environment, view epoch, stable tab id, nav ID, sleep ticket, resample page audio, audio-change invalidation|seeded state interleavings; isolated recovery driver; actual concurrent COM timings not exhaustively covered|
|S2 Deny web/native operations|mandatory setting readbacks; frame policy; no native message consumer in product, default deny|standalone zero-action example with positive control, localhost effects suite; physical clipboard/file picker and PDF menu remain open|
|S3 Save without blocking UI|one writer, one pending latest generation, error notification, bounded final wait with retained lock|slow writer/coalescing, deadline, Windows sharing fixture; HDD/VM power-cut NOT RUN|
|S4 Preserve state|last known good, bounded parser, legacy migration, current selection/order/pins, fail closed newer schema|storage::tests; lazy restore in acceptance.py|
|S5 Everyday controls|native menu, two additional persistent profiles, guest, URL-only history and bookmarks, search selection, tab list/reopen, themes|roundtrip storage, Windows GUI suite; no claim of full UIA/IME coverage|
|S6 Honest office measurements|benchmarks/run.py + protocol; actual memory hint readback, runtime supplied process count|five protocol tests, PDF synthetic markers; physical matched trials pending|
|S7 Supply and CEF|locked deps, Windows CI, fail closed missing mandatory API, independent sandbox prerequisite script|review exact runtime + toolchain recorded by QA, no CEF renderer shipped|
