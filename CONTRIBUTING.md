# Contributing

Keep repository documentation and UI text in English. Non-English fixtures are welcome when testing Unicode behavior.

Preserve the unchanged OpenConnect engine and network scripts. Keep the GUI unprivileged, preserve helper peer validation and graceful cleanup, and do not introduce plaintext credential storage. Read [AGENTS.MD](AGENTS.MD) and [SECURITY.md](SECURITY.md) before changing authorization or packaging.

## Validation

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/prepare_publication.py --check
```

Run platform packaging checks for changes to runtime lookup, network wrappers or installation. Tests must use synthetic credentials and must not modify host routes or DNS. Real VPN tests need explicit authorization. Describe what was checked and which target-platform scenarios remain unverified.

## Preparing the initial upload

```sh
python3 scripts/prepare_publication.py
```

Extract `dist/OpenConnect-EZ-source.zip` into a fresh directory, or use the checked source tree with `.gitignore`. Keep both Cargo lockfiles. Do not upload the working folder as an unfiltered archive: it contains local caches and private notes excluded from the clean export. Review every staged file with `git diff --cached --stat` and `git diff --cached` before committing.

The project repository is `https://github.com/eldarsudden/openconnect-ez.git`. The build workflow runs on a push or from Actions → Desktop builds → Run workflow once the workflow is on the default branch. Download packages from that run's Artifacts section. Matching version tags publish verified macOS archives to GitHub Releases after both architectures pass. Linux/Windows packages are opt-in during manual dispatch. No signing secrets are required. macOS outputs remain ad-hoc signed; the Windows installer remains unsigned.

Before a public release, enable private vulnerability reporting, secret scanning/push protection and dependency alerts where supported. Protect the default branch, require review and successful checks, and keep Actions approval enabled for outside contributors. Repository administrators configure these settings in GitHub; they are not changed by the source export.

## Versions and licenses

Update Cargo.toml, Cargo.lock, CHANGELOG.md and the macOS CFBundleVersion for a new release. Keep the GUI version separate from the engine version. Preserve license/attribution files and the engine's corresponding-source bundle in binary distributions. Do not publish a changed application under an already released version.
