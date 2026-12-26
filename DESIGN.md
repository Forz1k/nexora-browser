# Native UX

The interface uses Segoe UI on an opaque GDI surface. The mark is a two-stroke N. Background #0E1017, toolbar #171A24, selected surface #202432, primary #818CF8, text #E5E7EB and secondary #A7ADBE. Lucide line geometry is adapted for native controls. The app does not allocate another WebView for chrome or animate idle surfaces.

```text
┌ Windows caption ──────────────────────────────────────┐
│ N   [title   ×] [second   ×]  +                       │
│ ← → ↻  [native address / search] → Pin Sleep Mode RAM │
│ position / total    status or policy notice           │
├───────────────────────────────────────────────────────┤
│ Start                    or     WebView2 child        │
│      NEXORA                     untrusted site        │
│      search shortcut            no host overlays      │
│      keyboard hints                                   │
└───────────────────────────────────────────────────────┘
```

|State|Visible response|
|---|---|
|First start|Static mark, search shortcut and mode. Tab or Ctrl+L focuses the real edit control.|
|Loading|Stop replaces reload. The committed address follows SourceChanged.|
|Sleep|The selected tab changes first. A sleeping label appears only on engine confirmation.|
|Blocked or failed|A native notice appears above content. Retry with F5 where appropriate.|
|Resources|A native modal shows process coverage, private commit, controller count, sleep count and available system RAM.|

Focus is indicated by the edit outline or button underline. The address and buttons retain native accessibility roles. Narrow windows have a minimum size. Per-monitor DPI change resizes controls and fonts. Verify mixed monitors, IME candidate positioning, screen readers and 125–150% scaling independently. No animation to suppress in reduced-motion mode.

Future layout sketch only. A left rail would hold workspaces, search and a scrollable vertical tab list beside the same child rectangle. This depends on tab virtualization, active-item visibility and keyboard traversal. Light and high contrast themes need separate contrast testing. Actual screenshots belong in the private QA package.

## 0.2 native menu
Меню lists any of the 100 tab slots and opens recent tab, bookmarks, history,
profile, search-provider and theme actions. Ctrl+Shift+T reopens the most recently
closed safe URL without replaying POST or restoring page state. Ctrl+B/H show
bookmarks/history. For a local substring filter type text into the address edit,
then press Ctrl+B/H without submitting; this does not contact a search service.
Themes update native GDI colors without a second renderer. DPI, IME candidate
placement and assistive technology remain client-Windows acceptance items.
