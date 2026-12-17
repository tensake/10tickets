# 10Tickets · verification record

Scope: one local installation, isolated test data. A checked line records a
run, not blanket production certification. See the [capability matrix](docs/acceptance.md)
for product limits and [benchmark record](docs/benchmark.md) for raw results.

1. [x] Fresh bootstrap, migrations, authentication, workspace isolation,
   Aikyatchi shell and a first memory baseline. The first idle run **failed**;
   fixing glibc retention left Argon2 parameters unchanged.
2. [x] Two people, an external MCP client, Cyrillic Inbox, idempotent triage,
   competing claims, attribution, live updates, handoff, reconnect and restore.
3. [x] Workflow, hierarchy, collaboration, search and file tests. Two real
   browser profiles checked keyboard search, narrow layout, responsive drawer,
   Russian settings and independent themes.
4. [x] OpenAPI/tool contracts, signed loopback webhooks, retry failures,
   exports, diagnostics and a cold database + files restore. A damaged source
   or backup is rejected.
5. [x] Native x86_64 release and extracted bundle, browser test, formatting,
   strict native and WASM Clippy and 28 Rust tests (18 unit, 10 integration).
   The full load fixture and local container checks have separate measurements
   in [benchmarks](docs/benchmark.md).

### Tested local build · 0.1.0

Resource and browser checks use this native release process and the web
build below. The server load fixture does not depend on the client assets.
These SHA-256 values identify the local binaries; for downloads use the
checksums attached to the corresponding hosted release.

| File | SHA-256 |
| --- | --- |
| tentickets | `74079b190622287923ca9eb89b4032cb097b0d675127cd0c084cafddecc6af56` |
| tickets_bg.wasm | `50a98af51e15bf089782d47b4a3a5d346e51e2588c218b4db7f7cf1f547d1563` |
| tickets.js | `78f923bcb243f568b17359ea5cb4cecce8d62f26be280bfc8b9d1b54a9cdce9d` |
| app.css | `db4378a909d943304a81db8ed9d47e0abc61af459ff1525655e6954ec38ba25f` |

The release WebAssembly packaging step warns that symbol stripping removed
the target_features custom section. The generated module loaded and the
tested Chromium paths passed. This is not cross-engine certification.

## Reproduce or resume

Start with the [native setup and first sign-in](README.md#get-started).
In the source checkout, run `bash scripts/verify.sh --output target/bench.json`
and `bash scripts/package.sh`. Run the separate [Docker smoke](docs/operations.md#local-container-smoke-test)
on a local Docker host. No live user installation is needed.

- Next platform check: reproduce the sustained run on a physical 64-bit
  Raspberry Pi 5. A hosted ARM build is not that measurement.
- Before opening access beyond localhost, check the actual TLS reverse proxy,
  SSE reconnect and the chosen MCP harness. Test your own restore and rollback.
- Remaining UI checks include other engines, a physical phone, keyboard-only
  flows and a complete bilingual review. See [limits](docs/acceptance.md).
  Hosted Actions and tagged publication are tracked by their GitHub runs,
  not inferred from local checks.
