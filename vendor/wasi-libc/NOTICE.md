# Vendored wasi-libc

`include/` in this directory is vendored from the
wasi-sdk-24 release (`wasi-sysroot-24.0.tar.gz`,
sha256 `35172f7d2799485b15a46b1d87f50a585d915ec662080f005d99153a50888f08`).
Only headers are kept: nothing links `libc.a` (`build.rs` does not link
wasi-libc; malloc, libm, strtod and snprintf are ours), so it was removed.

- `include/`: the subset of wasi-libc's public headers that quickjs's C
  sources need to compile for `wasm32-unknown-unknown`.
  `wasi/api.h` carries one commented-out `#error` so it can be included
  outside an actual wasi target; the rest are unmodified aside from a
  provenance comment at the top of each file.

wasi-libc is licensed MIT / Apache-2.0 WITH LLVM-exception / Apache-2.0
(https://github.com/WebAssembly/wasi-libc/blob/main/LICENSE); wasi-sdk,
which builds and publishes this compiled artifact, is Apache-2.0 WITH
LLVM-exception (https://github.com/WebAssembly/wasi-sdk/blob/main/LICENSE).
Both are permissive with no copyleft terms; only the headers above are vendored here, not wasi-sdk's clang/LLVM toolchain.

To update, take the headers from the same release's sysroot and re-run the build to confirm every include still resolves.
