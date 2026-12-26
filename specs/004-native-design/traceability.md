# Requirements to evidence
| ID | Code | Effect-oriented check |
|---|---|---|
| D1 | design.rs, ui.rs, panels.rs | pure geometry matrix; own-window captures; 30/100 lazy rows |
| D2 | panels.rs, main.rs | native settings change while real page survives; app-only PrintWindow marker |
| D3 | metrics.rs, resources(), inspector() | two actual off-STA samples, cancellation; unknown not zero |
| D4 | watchdog.rs, main.rs | delay one genuine successful SDK completion in instrumented test binary only; confirm live editor survives |
| D5 | browser-core/storage.rs | expired/unknown schema; backup, sharing violation; typed data without query/fragment; settings-only export |
| D6 | ui.rs tab input and main.rs select | stable logical identities for move/close; preserve active controller |
| D7 | benchmarks/design_compare.py, resource_soak.py | anonymous interleaved pairs and exact-duration trace; no projection to other hardware |
| D8 | existing engine.rs | sandboxed WebView2, denying unexpected protocols/downloads and permission; actual effect regression suite |
Results must name the source, artifact and Windows run. For client-only rows, record NOT_RUN rather than importing older results.
