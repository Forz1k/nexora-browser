# ADR 002 • Native host

Choose a single DPI-aware Win32 STA with native text input and event-driven GDI chrome. This avoids a second web UI and a continuously running render loop. The engine is a child HWND, so reserve a fixed toolbar rectangle and keep diagnostic dialogs outside it. Use system fonts, explicit focus and keyboard actions. DirectWrite and Direct2D may improve text and scaling. egui with wgpu would add a graphics stack and require verifying accessibility, IME and idle costs. Revisit after actual DPI and input testing.
