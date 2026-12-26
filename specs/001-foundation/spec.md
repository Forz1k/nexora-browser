# 001 • Windows foundation

The decision is whether a small native shell with deferred page creation warrants further comparison with Opera GX on home and office hardware. This milestone is an unsigned engineering build.

|ID|User story and observable acceptance|
|---|---|
|F1 P1|On x64 Windows I can open a keyboard-accessible native start screen without a web process. Resizing keeps page content below the toolbar.|
|F2 P1|I can enter HTTP(S) or a search, see the effective address, switch, close and create tabs, stop, reload and traverse history. Failed navigation has a visible outcome.|
|F3 P1|As a user of untrusted sites I get no privileged bridge, external launch, popup, unapproved download, permission grant or invalid certificate exception. Missing security APIs prevent startup of that controller.|
|F4 P1|On restart, only validated session locations return as metadata. No automatic replay of submissions. QA never opens my regular profile. Crashes, malformed files, overlapping opens and delayed callbacks must be safe.|
|F5 P1|I can select Balanced or Office Lite and explicitly suspend a tab. An active or important page is never automatically destroyed. An unsupported operation is visible.|
|F6 P2|I can inspect aggregate process memory with units and scope. The lab records baseline, repeated synthetic pages and latency, with missing counters stated.|
|F7 P2|Maintainers can run locked tests and builds, review dependencies and trace a private QA archive to the public branch. Owner review remains separate.|

Use a synthetic Windows 4 GiB, 2–4 thread, 1366×768 office target and an 8 GiB 1080p target. Home targets 32 GiB QHD. A 2 GiB test is exploratory. None is a support statement. No extensions, synchronization, AI, custom engine, DRM changes, password manager or updater in this milestone.
