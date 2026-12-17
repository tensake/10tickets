# Native releases

**Consumers:** use the matching Linux archive from this repository's Releases.
GitHub may also list automatically generated source archives; those are not
binaries. Use a 64-bit Linux host with glibc compatible with Ubuntu 24.04.
The AArch64 package is for 64-bit ARM Linux, not 32-bit Raspberry Pi OS.
A hosted ARM64 check does not establish memory use on a Pi.

Download the archive for `uname -m` and its release's `SHA256SUMS` into an
empty directory. Replace the example tag with the version you selected:

```sh
set -eu
tag=v0.1.0
bundle="10tickets-$tag-linux-$(uname -m)"
awk -v f="$bundle.tar.gz" '$2==f' SHA256SUMS | sha256sum --check --strict -
tar -xzf "$bundle.tar.gz"
cd "$bundle"
./tentickets
```

Use the first-owner instructions in [README](../README.md). For upgrades,
retain the old version and use a separate data directory and a tested
[snapshot](operations.md). Checksums protect against transfer errors, not
a compromised release source.

## Maintainers

1. Review the branch and its CI. Use the **same stable X.Y.Z version** in
   both Cargo manifests. Refresh Cargo.lock, verify its diff and run
   `python3 scripts/version.py` to see the expected tag. Rehearse
   `bash scripts/package.sh` on the intended native architecture.
2. Release only by intentionally pushing a matching annotated tag `vX.Y.Z`
   at the reviewed commit. Never reuse a released tag. A normal branch
   push or PR cannot run the publication job.
3. The tag gate checks both versions. The reusable CI workflow compiles
   the client and server on native Linux x86_64 and ARM64 runners, extracts
   each package and tests it using disposable data. Only the tag workflow
   collects those archives. The final job, and only that job, has
   `contents: write`. It creates one release for the **existing** tag with
   both archives, generated notes and SHA256SUMS. It neither deploys a
   service nor pushes an image.
4. Check the release page, both downloads and the checksums. On failure,
   inspect the first failed job; a version mismatch requires correcting
   the package versions/tag, not bypassing the gate. Mark a prerelease or
   amend release notes manually if needed. A partial publication must be
   reviewed before retrying; the workflow does not overwrite releases.

The private repository needs Actions enabled, hosted Linux runner access
and available minutes. Dependencies come from rustup, crates.io and the
pinned Aikyatchi repository. CI runs the Rust suite, checks formatting
and linting, validates Compose, exercises the release package and runs a
short memory regression fixture. The x86 runner also uses ChromeDriver and
Chrome. Repeat the [full load test](benchmark.md) before making resource
claims. No personal access token, user data, Docker registry credentials
or application secrets are required in CI.
