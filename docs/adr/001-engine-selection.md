# ADR 001 • Engine selection

Provisional decision for the first native trial. Use WebView2 Evergreen through webview2-com on Windows x64. Keep one environment per profile, hide background views and defer creation. Native events expose effective URI, process failure, permissions, downloads, memory targets and suspension. This reduces packaging and update work. It does not establish a memory or compatibility advantage.

CEF offers direct Chromium control, subprocess policies and request contexts. It requires a matching binary bundle, sandbox bootstrap, wrapper, license distribution and a patch pipeline. Without those we cannot establish safe launch or compare CPU, startup, GPU, footprint or RAM. Servo remains a research option pending site compatibility and isolation validation.

Reopen if essential websites, profile isolation, policy enforcement or low-end targets fail. Authentication, extensions, DRM, PDF and codecs need individual tests. Opening another browser cannot transfer arbitrary site sessions.
