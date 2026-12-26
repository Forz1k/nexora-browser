# Tasks and dependencies

- T01 Check repository ownership, protection and engine prerequisites.
- T02 After T01, model address and lifecycle policy with rejection and race tests.
- T03 After T02, wire Win32, profile lock, atomic storage, COM events and fail-closed interception.
- T04 Add mode-specific memory hints, pressure hysteresis and manual suspension after T03.
- T05 Run locked Windows build, dependency checks and synthetic server tests. Record GUI and process evidence outside the repository.
- T06 Reconcile all gaps and verify the source, artifact and archive hashes before handoff.

Task descriptions are not evidence of completion. See the convergence review and the specific QA archive.

## Phase 1: Convergence

- [ ] T007 Verify disabled message delivery, clipboard and frame-level permission boundaries across supported runtimes per F3 (partial).
- [ ] T008 Verify interrupted writes and persistent profile locks under slow-storage fault injection per F4 (partial).
- [ ] T009 Validate multi-DPI, IME, accessibility and full keyboard traversal on physical Windows desktops per F1 and F2 (partial).
- [ ] T010 Measure soft budgets, warm-page pressure, hard faults and input latency on physical 4 GiB hardware per F5 and F6 (partial).
- [ ] T011 Qualify CEF bootstrap isolation and extract a second engine adapter only after a safe trial per plan step 1 and F7 (partial).
