# SatComp patches to baseview (rev 9a0b42c09d712777b2edb4c5e0cb6baf21e988f0)

Vendored through `[patch]` in `rust/Cargo.toml`. Patches 1-4 are Linux / X11 (`src/x11/window.rs`, `src/gl/x11.rs`); 5 is macOS; Windows is
untouched.

1. `WindowHandle::close` waits (max 1.5 s) for the window thread to finish. Upstream only set a flag (its own FIXME), the host then destroyed
   the parent X window while the thread was still drawing, and Mesa's DRI3 code waited forever for a Present event of a drawable that no
   longer existed, holding the process-wide libGLX lock (frozen REAPER UI with several plug-ins loaded, 2026-11-15).
2. `open_parented` waits at most 4 s for the window thread (upstream: forever).
3. `Drop for WindowInner` destroys the GLX context while the display connection is still open, and `GlContext::drop` releases and destroys it
   (upstream leaked one context per editor open).
4. `swap_buffers` no longer panics the window thread on an X error of a drawable the host just destroyed.
5. macOS (`src/macos/window.rs`): the frame timer runs in `kCFRunLoopCommonModes` (upstream: the default mode only), so the editor
   keeps drawing while the host tracks a menu or runs a modal loop (froze with REAPER's FX-window context menu open, 2026-12-08).

When updating baseview, re-apply these or check whether upstream fixed the FIXME in `WindowHandle::close`.
