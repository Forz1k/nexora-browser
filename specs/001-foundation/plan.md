# Implementation plan

1. Create a protected repository and review risks before running untrusted pages. Check Windows toolchain and sandbox prerequisites for each engine.
2. Define a pure Rust policy library, then a single STA desktop executable with a process-local event queue. A shared environment creates one controller per materialized tab. Isolate COM in the adapter.
3. Verify parsing, session validation and lifecycle transitions before adding UI. Exercise local pages, failures and profile isolation. Capture only the app window.
4. Compare explicit tab counts in clean profiles. Report memory, latency and unavailable counters separately. Review discrepancies against acceptance tests and package from an identified commit.

Keep dependencies locked. Native Win32 controls handle input, GDI paints static surfaces. A JSON snapshot suffices for a bounded list of addresses. No history database until queries require one.
