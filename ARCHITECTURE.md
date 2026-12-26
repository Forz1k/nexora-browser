# Architecture

```text
Win32 message pump (STA)
   │  commands, timers, DPI, focus
   ▼
Desktop App ──────────────── browser-core
   │  tab ID + generation     URL policy, lifecycle, pressure, snapshots
   │
   ├─ ui.rs              native Edit, owner-drawn Buttons and GDI
   ├─ metrics.rs         Toolhelp process tree and private commit
   └─ engine.rs          one Evergreen environment per locked directory
          └─ controllers by materialized tab
                 └─ vendor-managed renderer, GPU, utility and network processes
```

There is no local HTTP service in the product. The loopback server lives only in the external test harness. The desktop has no background agent, updater, database, JS bridge or persistent log.

## Engine boundary

Environment creation takes the host HWND and a dedicated directory. The adapter verifies the resolved profile and required COM interfaces before navigation. Controller creation yields a keyed Ready event. Attach registers interception, preferences and event handlers. A View owns a controller, exposes visibility, memory hints, suspend and audio queries, and closes on Drop. The desktop still calls WebView2 for navigation, resize, resume and focus. This is a deliberately partial abstraction pending a second viable engine.

|Capability|Contract and failure|
|---|---|
|Address, navigation, history, stop|Only validated HTTP(S) enters the host. SourceChanged updates the address. Navigation IDs separate superseded completions. A failed operation produces a visible notice.|
|Environment and view|UI STA only. Late Ready after removal closes the controller. An unexpected directory or absent mandatory security interface prevents attachment.|
|Focus, bounds, visibility|One visible child below the native controls. Resize on WM_SIZE and monitor changes. No fullscreen host transition.|
|Resource controls|A failed hint is reported. A failed or unsupported suspension leaves the tab available. Missing audio information blocks manual sleep.|
|Process failure|Invalidate the view identity and require explicit retry. Browser failure resets the environment. No automatic replay.|
|Unsupported|No engine switch, extensions, permission grants, password management, native messaging, downloads or sync.|

## State and races

```text
Uninitialized → Restoring → Loading → Active ⇄ Background
Discarded ─────┘              │          ▲           │
                             Failed      └─ Suspended
                               │
                               └─ explicit retry
Any live state → Closing → removed
```

Discarded represents persisted metadata. An explicit sleep request is issued only after selection changed. A ticket is valid only for the same background generation. Late completions cannot revive removed tabs. Pin and sound protection are independent of lifecycle. Unknown editor, POST, call and SPA state prevents all automatic suspension or discard. No form inspection.

The COM event handlers queue small owned events and post a wake message. The outer loop applies them outside the window procedure. A 700 ms resettable timer coalesces writes. Synchronous flush and rename may still stall the UI on a slow disk. One writer holds the profile file lock. A bounded session snapshot uses a sibling temporary file and atomic rename. Truncated or invalid input defaults to an empty session. A crash before a pending save can lose the last changes.

## Policy

Balanced uses the normal memory target. Office Lite requests LOW for hidden, unpinned controllers. System pressure also triggers hints below 512 MiB available and clears above 1024 MiB after a 30 second cooldown. A 15 second timer skips pressure sampling while minimized. The process monitor runs on demand. No forced working-set trimming, pagefile changes or global cache manipulation.

An office target of 768–1024 MiB and one or two warm background pages is provisional. The current policy favors user state and does not guarantee either limit. A future adapter needs reliable app-state protection, a measured profile budget, an asynchronous storage worker and explicit capability discovery before automated eviction.

## 0.2 (supersedes the 0.1 persistence description above)
The UI creates a sanitized metadata snapshot; a single worker serializes, syncs and
renames it. Its mutex guards a latest-only pending slot, never disk or COM. It
keeps the profile lock while finishing, even on a missed shutdown deadline.
JSON v2 stores safe locations, order, selected slot, pins, preferences, and bounded
URL lists. A last-known-good sibling can recover a truncated primary. Unsupported
schemas are opened without overwriting them. Acknowledged rename is not a
power-loss guarantee. Policy checks do not claim isolation from hostile code
already acting as the same Windows account.
Controller callbacks carry (tab, environment epoch, view epoch); source/title
also capture the current navigation generation in the callback STA. SourceChanged
does not itself expose a navigation ID. Same-document and redirect ordering still
depend on WebView2's event semantics. Explicit sleep rechecks the selected view and
audio after the modal loop, rejects pending state changes, and never enables auto-discard.

## 0.3 (supersedes earlier policy/metrics)
See [ADR-003](specs/003-resource-engine/ADR-001.md) and [requirements](specs/003-resource-engine/traceability.md). Live URLs are kept separately from sanitized persisted descriptors; exact deep links can be retained explicitly in the current window only. Read-only guides are session-only. Inspector collects on demand off the UI apartment. Closing a controller is not killing a renderer.
