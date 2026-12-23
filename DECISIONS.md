# Decisions
1. **Host-on-PC, not a cloud server.** The only option with no recurring cost and no third party. The same server runs headless (`afterlight-server`) for an always-on machine.
2. **Trust by fingerprint.** The invitation carries the host certificate's SHA-256. No domain, public CA or paid certificate, and an interceptor can't substitute its own.
3. **One transfer core for streaming, downloading and progressive playback**, instead of three.
4. **Relay through the host's own PC** when two friends can't reach each other. It's labelled in Downloads, free, and limited by the host's upload speed.
5. **libmpv loaded at run time into our own child window** pinned below a transparent WebView2, so stacking never depends on creation order. Prior art: `tauri-plugin-libmpv` uses a transparent WebView over libmpv on Windows. A separate video window is the fallback.
6. **WebRTC from WebView2 for voice, as a mesh.** Brings Opus, echo cancellation and noise suppression; LiveKit would need a server.
7. **Python only as a short-lived worker**, installed privately by the bundled `uv`. Exiting is what guarantees GPU memory is freed.
8. **Translation: Ollama first, MADLAD-400 3B second.** A language model sees 20 lines plus context, so names and jokes carry; MADLAD (Apache 2.0) works line by line. NLLB-200 was rejected: its license is non-commercial.
9. **LGPL builds of FFmpeg and libmpv**, dynamically linked.
10. **Cross-built with the GNU toolchain** because Microsoft's downloads weren't reachable. An MSVC build on Windows is preferable for releases.
