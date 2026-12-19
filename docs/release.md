# Releases

**Consumers:** use the matching Linux archive from this repository's Releases.
GitHub may also list automatically generated source archives; those are not
binaries. Use a 64-bit Linux host with glibc compatible with Ubuntu 24.04.
The AArch64 package is for 64-bit ARM Linux, not 32-bit Raspberry Pi OS.
A hosted ARM64 check does not establish memory use on a Pi.

Download the archive for `uname -m` and its release's `SHA256SUMS` into an
empty directory. Replace the example tag with the version you selected:

```sh
set -eu
tag=v0.1.2
bundle="10tickets-$tag-linux-$(uname -m)"
awk -v f="$bundle.tar.gz" '$2==f' SHA256SUMS | sha256sum --check --strict -
tar -xzf "$bundle.tar.gz"
cd "$bundle"
./tentickets
```

Follow the [first sign-in steps](getting-started.md#first-sign-in). For upgrades,
retain the old version and use a separate data directory and a tested
[snapshot](operations.md). Checksums protect against transfer errors, not
a compromised release source.

## Containers

The release workflow also publishes
`ghcr.io/tensake/10tickets:<release-tag>` for Linux AMD64 and ARM64.
The GitHub release notes list the tag and the manifest digest you can pin.
See [Docker Compose](getting-started.md#docker-compose) for setup.

## Maintainers

1. Review the branch and its CI. Use the **same stable X.Y.Z version** in
   both Cargo manifests. Refresh Cargo.lock, verify its diff and run
   `python3 scripts/version.py` to see the expected tag. Rehearse
   `bash scripts/package.sh` on the intended native architecture.
2. Release only by intentionally pushing a matching annotated tag `vX.Y.Z`
   at the reviewed commit. Never reuse a released tag. A normal branch
   push or PR cannot run the publication job.
3. The tag gate checks both versions. The reusable CI workflow builds and
   tests the Linux x86_64 and ARM64 archives. The container job uses those
   archives as its inputs, smoke-tests the AMD64 container and publishes a
   versioned multi-platform image to GHCR. Only that job has
   `packages: write`.
4. Once the registry manifest is verified, the final job publishes the
   GitHub release with both archives, SHA256SUMS and the image digest. Only
   that job has `contents: write`. Check the release downloads, image
   platforms and digest after publication. Review any partial publication
   before retrying the failed job.

The private repository needs Actions enabled, hosted Linux runner access
and available minutes. Dependencies come from rustup, crates.io and the
pinned Aikyatchi repository. CI runs the Rust suite, checks formatting
and linting, validates Compose, exercises the release package and runs a
short memory regression fixture. The x86 runner also uses ChromeDriver and
Chrome. Repeat the [full load test](benchmark.md) before making resource
claims. No personal access token, user data, Docker registry credentials
or application secrets are required in CI.
