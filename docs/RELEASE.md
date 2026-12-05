# Release process

lanpull releases are built locally from a tagged commit. There is no hosted
CI. Publication is a local `gh` step: the archive, checksum, and notes are
attached to a GitHub Release (draft first by default), and the same files can
also be handed to the team directly.

## Versioning

- The product version lives in `[workspace.package]` in ` Cargo.toml`;
 the git tag is `v<version>` and follows Semantic Versioning.
- `client/VERSION` is the client's own self-update version (2.3.2 in the 1.0.0
 release). It changes only when `pull.py` changes, and is listed in the
 release notes.
- `CHANGELOG.md` is the source of the release notes; the archive carries the
 matching `RELEASE_NOTES.md`.

## One-time setup

```bash
make setup    # Rust toolchain and the gate tools, including cargo-about
```

`make setup` installs the pinned kantei tool set, including `cargo-about`. On a
machine set up before the migration, `cargo install --locked cargo-about` is the
fallback.

## Build

The working tree must be clean: the release is built from a commit, and the
script refuses uncommitted changes. It requires a gate receipt that verifies
for HEAD and carries a signature over its digest: take the receipt with
`GATE_RECEIPT=<path> kantei run --receipt` out of tree and hand it over, or
run `GATE_SIGNING_KEY=<home>/.config/kantei/keys/lanpull-release kantei run
--receipt` in place. The public key is committed as `release.pub`, so the
signature is checkable by anyone; `kantei receipt verify --for release` will
additionally demand the full catalogue once the excluded-gate policy (dast,
security-headers, language, licenses-check) is resolved.
Use `make release-check` to rehearse the same staging and checks from a working
tree without requiring a commit; it still writes `dist/` but never tags or
publishes.

```bash
git status --short        # must be empty
make release
```

Output:

```text
dist/lanpull-v1.0.0.tar.gz
dist/SHA256SUMS
dist/SHA256SUMS.minisig   # detached signature over the checksum list
dist/COMMIT           # commit the archive was built from
dist/lanpull-v1.0.0/       # staging directory, safe to delete
```

The script checks the staged binary and client versions, checks that the binary
is statically linked, and uses the `## [<version>]` CHANGELOG section (falling
back to `Unreleased` with a warning) for `RELEASE_NOTES.md`.

The archive is reproducible: tar entries are sorted with the commit-time
`SOURCE_DATE_EPOCH`, the numeric owner is fixed, and gzip stores no timestamp.
`make release-repro` runs the staging twice and compares the SHA256 values.

The script prints the archive hash. After reviewing the archive, create an
annotated tag and put the hash in its message, so the checksum is available
from git as well as next to the archive:

```bash
git tag -a v1.0.0 -m "lanpull 1.0.0" \
 -m "SHA256 (lanpull-v1.0.0.tar.gz): <hash>"
git push origin v1.0.0
```

## Publish to GitHub

The GitHub CLI is a release-only tool. Install it from the distribution
package (`apt install gh` on Debian/Ubuntu; 2.46 or newer covers this flow) or
from its release tarball on systems without a package. Authenticate once:

```bash
gh auth login
```

Build first (`make release`), then create a draft and review it:

```bash
make publish-draft
gh release view v1.0.0 --web
gh release edit v1.0.0 --draft=false
```

`make publish` creates a public release directly. Both commands verify
`dist/SHA256SUMS`, require the annotated tag to exist, to point at HEAD, and to
carry the same hash; they also require `dist/COMMIT` to match HEAD and upload
`SHA256SUMS.minisig` with the archive. The script never creates or pushes a tag
itself. It uploads the tarball, `SHA256SUMS`, `SHA256SUMS.minisig`, and notes
(the release notes plus the hash and the verification line). An existing
release is not touched unless `scripts/publish.sh --clobber` is used, which
replaces its assets and notes.

## Archive contents

```text
bin/lanpull           static x86_64-unknown-linux-musl binary
client/pull.py, client/VERSION client bundle for --self-update
systemd/lanpull.service     unit template
config/lanpull.conf.example   configuration template
README.md LICENSE
THIRD_PARTY_LICENSES.md     licenses of the statically linked crates
RELEASE_NOTES.md        the CHANGELOG section for this version
docs/              the public reference, security, contributing, release docs
 Cargo.toml        build metadata referenced by the README badges
client/pyproject.toml      client tooling metadata referenced by the README badges
```

The archive contains no configuration, credentials, keys, or `CHANGELOG.md`.

## Verify

```bash
rsign verify -p release.pub SHA256SUMS
sha256sum -c SHA256SUMS
tar -xzf lanpull-v1.0.0.tar.gz
./lanpull-v1.0.0/bin/lanpull --version     # 1.0.0
./lanpull-v1.0.0/client/pull.py --version    # 2.3.2
```

`release.pub` is committed in the source repository. Compare the hash with the
one in the annotated tag (`git show v1.0.0`). The signature authenticates the
checksum list; the checksum detects a corrupted or replaced archive.

## Rollback

Delete the tag and the distributed archive, fix the problem, bump the patch
version, and rebuild. Never re-tag the same version with different bytes: the
hash in the tag message is the record of what was released.

## Explicitly out of scope

- SBOM generation (the lockfile and `cargo audit bin` cover the inventory).
- Artifact signing (checksums only for now).
- Reproducible builds byte-for-byte.
- A hosted CI workflow or an automated release pipeline; publication is the
 local `gh` step above.
