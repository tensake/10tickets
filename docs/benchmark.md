# Measuring 10Tickets

Goals for the release **server process**, including SQLite and worker threads:
under **15,000,000 B** at warm idle and under **50,000,000 B** for ordinary use.
These are decimal MB. A result only describes the binary, hardware and workload
measured. No memory cap is applied. The generator, proxy and browsers are not
counted; Docker stats and process RSS are different metrics.

## Reproduce on the target Linux host

Use the [native build](getting-started.md#build-from-source) on the actual host, not under emulation.
Python 3.11+ with SQLite FTS5, access to the process's own /proc files and
free space for an isolated fixture under target/ are required. No npm or
Python package installation. From the checkout:

```sh
bash scripts/build.sh
python3 scripts/bench.py --seconds 120 --idle 10 --runs 2 --output target/bench.json
```

The generator only uses temporary loopback ports. It copies the binary to
test a stable build and creates a **new** local data directory each run;
normal TEN_DATA, credentials and servers are never used. It reports JSON
with platform, page size, CPU, binary SHA-256, elapsed and CPU seconds,
latency percentiles (successful end-to-end calls in ms, nearest rank), live
event counts, errors, RSS and PIDs. An error or observed threshold miss
causes a nonzero exit. Check `not_exercised` even after a clean exit.
A short smoke such as `--seconds 8 --idle 2` is not a sustained result.

- Bootstrap, four invitees, one named read/write token per person and ten
  projects use the real API. With the server stopped, insert 1,000 tickets
  into each project and five comments per ticket in SQLite. FTS triggers run.
  These synthetic current-state inserts do **not** simulate years of history.
  Reopen the database in a new process and log in five users. Fetch ticket
  details, a 30-card board page and project context. Then measure warm idle.
- Five concurrent HTTP clients refresh a board, edit separate priorities and
  rotate searches in English, Russian and Japanese. Each loop includes one
  second of think time. Five authenticated SSE streams reconnect every 12
  events with Last-Event-ID. Five independent MCP clients negotiate and poll
  changes and ticket details via the real /mcp route. Transport is stateless:
  those are clients with their own tokens and cursors, not five server session
  allocations. A sixth HTTP loop logs a rotating user in and out every four
  seconds. Streams receive a final Inbox write to unblock readers on shutdown.
  Each browser-side loop also renews live presence every 15 iterations. The
  last project has a dedicated webhook: two test deliveries must be recorded
  successful and authenticated by HMAC-SHA256 over the exact HTTP bodies at a
  temporary, explicitly allowed loopback listener. These are protocol clients;
  the two Chromium sessions are a separate UI correctness check.
- After load ends, take another idle window after 250 ms. Measure two bursts
  independently, each starting a new server over the same fixture: 30 logins
  (10 concurrent), then 15 one-MiB uploads (two concurrent, the service limit)
  with a byte-for-byte authenticated download after each one.
- RSS samples come from Linux smaps_rollup every ~20 ms under load and ~100 ms
  at idle. VmHWM in status is a separate kernel high-water mark since server
  start, so idle rows' HWM includes earlier activity. Active assessment takes
  the greater of sampled peak and process HWM. Timings include localhost
  HTTP, fresh connections and generator scheduling. CPU percent uses one
  logical core as 100%, summed over server threads only.

## Raspberry Pi 5 / ARM64

Not measured. On the Pi itself use a 64-bit Linux userspace and an unprivileged
account. Copy this private source tree **without** target, web/dist or data,
install the native prerequisites in the README and check `uname -m` reports
`aarch64`. Run the commands above natively with local storage. If compiling the
web client on a larger host, copy its matching web/dist, run
`cargo build --locked --release -p tentickets` on the Pi instead of the
combined build, then run the same generator. Record the kernel page size,
cooling and storage alongside target/bench.json. Do not project x86 numbers
onto ARM.

## Runs

### v0.1.1 Linux release

The [published x86-64 archive](https://github.com/tensake/10tickets/releases/tag/v0.1.1)
was checked against `SHA256SUMS` and tested on a Core Ultra 5 225H running
CachyOS, Linux 7.3.6, glibc 2.44, with 4 KiB pages. To repeat this run from
the matching source checkout, point `bundle` at the extracted directory:

```sh
bundle=/absolute/path/to/10tickets-v0.1.1-linux-x86_64
TEN_TEST_BINARY="$bundle/tentickets" TEN_TEST_ASSETS="$bundle/web/dist" \
  python3 scripts/bench.py --seconds 120 --idle 10 --runs 1 --output target/bench.json
```

| Phase | Max sampled RSS (bytes) | Process high-water mark (bytes) |
| --- | ---: | ---: |
| Warm idle | 10,383,360 | 28,569,600 |
| Two-minute workload | 32,657,408 | 32,538,624 |
| Idle after workload | 12,275,712 | 32,538,624 |
| Login burst | 29,024,256 | 28,356,608 |
| Upload and download burst | 10,670,080 | 28,385,280 |

The run recorded no errors. Five MCP clients connected, the live event
streams received 2,925 events and both signed test deliveries succeeded.
The [raw run data](benchmark-v0.1.1-linux-x86_64.json) includes the binary
hash, timings, CPU use and per-operation counts. The older runs below use
a different machine and build.

### Development host

Desktop control during development, Linux x86_64, CachyOS 7.3.8-1-cachyos,
4,096 B pages, i5-13400F (16 logical CPUs), glibc 2.44, rustc 1.99.0.
Cargo release: size optimisation `s`, thin LTO, one codegen unit,
panic abort, symbols stripped.

The first eight-second smoke (before allocator work; no uploads or hooks)
failed idle at **28,340,224 B**. Peak active RSS was 30,326,784 B with 200
SSE messages, 15 reconnects, five MCP clients and zero request errors. The
30-login burst peaked at 27,471,872 B. This is a baseline, not an acceptance
result. The first build retained password-hashing scratch space on glibc.

The Linux/glibc executable now requests a fixed 128 KiB mmap threshold before
starting workers. That lets the allocator unmap large temporary password
buffers rather than keeping them in a reusable arena. The Argon2id parameters
are unchanged. Neither the benchmark nor the server sets a memory cap.

### Development comparisons

Intermediate release binaries, one 120-second ordinary run each, 10 seconds
idle before and after, ten projects, 10,000 tickets, 50,000 comments. All
three runs had zero recorded errors. RSS maxima in **bytes**, not KiB.

| SHA-256 prefix and stage | Warm idle | Active | Kernel HWM | After idle |
| --- | ---: | ---: | ---: | ---: |
| 36a64afa · after allocator fix, no hooks or presence | 8,744,960 | 30,351,360 | 30,306,304 | 10,158,080 |
| 8912402d · added signed hooks, no presence | 10,121,216 | 31,989,760 | 31,649,792 | 11,825,152 |
| 53578ae0 · added presence | 10,153,984 | 31,887,360 | 31,608,832 | 11,956,224 |

Kernel counters and smaps use different accounting and sampling. VmHWM can
read slightly below a smaps sample. Earlier runs are not repeats of the
final binary; each row identifies the tested stage.

### 0.1.0 local release server · x86_64

Server SHA-256: `74079b190622287923ca9eb89b4032cb097b0d675127cd0c084cafddecc6af56`.
[Full run data](benchmark-linux-x86_64.json) includes PIDs, sample counts and
the latency distributions. **No workload errors.** The 5,920 active samples
peaked at **32.322 MB**; warm idle **10.023 MB**, idle after use **11.944 MB**.
Both thresholds passed for this workload. The test measures a self-hosted
server, not the whole machine. A separate local container build ran on the same
host during the measurement; throughput numbers are not a capacity claim.

| Phase | Seconds | Max sampled RSS (B) | VmHWM (B) | CPU, one core |
| --- | ---: | ---: | ---: | ---: |
| Warm idle, 101 samples | 10.002 | 10,022,912 | 28,385,280 | 0.00% |
| Ordinary | 120.010 | 32,321,536 | 32,272,384 | 5.97% |
| After idle, 101 samples | 10.001 | 11,943,936 | 32,272,384 | 0.00% |
| Login burst | 1.524 | 28,999,680 | 28,618,752 | 84.64% |
| Upload + download burst | 0.207 | 9,912,320 | 28,016,640 | 43.54% |

Five MCP clients negotiated 2025-11-25, 40 presence calls included 36
observations of all five people online, five SSE connections reconnected
245 times in total and received 2,975 events. Both HMAC deliveries passed.

| Request | Successes | p50 ms | p95 ms | p99 ms |
| --- | ---: | ---: | ---: | ---: |
| Board page | 595 | 1.04 | 2.56 | 5.87 |
| Edit | 595 | 3.91 | 9.21 | 16.64 |
| Search | 590 | 3.19 | 17.21 | 51.17 |
| MCP changes | 598 | 1.24 | 8.07 | 19.36 |
| MCP ticket | 593 | 3.21 | 17.08 | 33.83 |
| Sign in | 30 | 27.41 | 55.59 | 56.90 |
| Sign in, burst | 30 | 492.86 | 529.81 | 546.11 |
| Upload, burst | 15 | 19.95 | 28.30 | 28.30 |
| Download, burst | 15 | 6.55 | 12.02 | 12.02 |

The sample window is two minutes, not a long-term soak. This does not
establish a worst-case bound under unbounded inputs, arbitrary traffic or
very large histories. Repeat against representative data before sizing a host.

### Docker (different measurement)

[Docker smoke](operations.md#local-container-smoke-test) on this desktop
checked the server, static WASM, setup, one ticket and an authenticated file
round-trip with temporary storage. The earlier schema 5 build reported
4,435,968 B current / 25,034,752 B peak; the first schema 6 build reported
5,791,744 B current / 25,350,144 B peak. These are cgroup v2 memory.current
and memory.peak, not a repeat of the seeded workload inside Docker.

The final build with list scroll restoration (schema 6, image ID prefix
`c51a70823da4`) passed the same Docker checks on Linux x86_64. It recorded
**5,771,264 B current, 25,407,488 B peak**. The test container was stopped
and automatically removed.
