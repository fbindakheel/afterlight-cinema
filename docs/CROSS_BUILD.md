# Building the Windows installer on Linux
Needs: Rust 1.97 with the `x86_64-pc-windows-gnu` target, `gcc-mingw-w64-x86-64`, `nsis`, Node 22, and `scripts/fetch-runtime.sh` run once.
```
cd apps/desktop && npm ci && npx tauri build --target x86_64-pc-windows-gnu
```
If the target was added without rustup, put the toolchain's own `bin` first in PATH so the Tauri CLI doesn't consult rustup.
