<div align="center">

# lanpull

[![Rust](https://img.shields.io/badge/Rust-1.88%2B-orange?style=flat&logo=rust&logoColor=white)](Cargo.toml) [![Python](https://img.shields.io/badge/Python-3.11%2B-3776AB?style=flat&logo=python&logoColor=white)](client/pyproject.toml) [![TLS](https://img.shields.io/badge/TLS-pinned-brightgreen?style=flat&logo=letsencrypt&logoColor=white)](#security-model)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE) [![Platform](https://img.shields.io/badge/Platform-Linux-blueviolet?style=flat&logo=linux&logoColor=white)](#requirements) [![Reference](https://img.shields.io/badge/docs-REFERENCE-blue?style=flat)](docs/REFERENCE.md)

A minimal, manual file-distribution tool for a local network.

<a href="docs/REFERENCE.md"><strong>Explore the reference ▶</strong></a>

</div>

The server publishes one or more shared directories over HTTPS; clients pull the
latest version on demand, replacing changed files and removing files that no
longer exist on the server. There is no automatic synchronization, no version
history, and no rollback.

Sometimes a small group of machines on one LAN needs to exchange large office
files that are updated rarely and replaced whole. A background sync daemon is
then more machinery than the job needs. `lanpull` takes the opposite approach:
the owner edits the files on one machine (the server), and the operator walks to
each client and runs one explicit command that fetches only what changed,
resumably, over a pinned TLS channel. Nothing runs in the background, nothing is
stored twice, and every pull is an intentional act. It is not a replacement for
Git, Syncthing, or Nextcloud — it is a deliberately small pull-only mirror for a
trusted local network.

<p align="center">
  <a href="#quick-start">Quick start</a> •
  <a href="#security-model">Security</a> •
  <a href="#troubleshooting">Troubleshooting</a>
</p>

## ✨ Features

- **Pull-only and explicit** — no daemon, no watcher, no auto-sync.
- **Resumable transfers** — a dropped connection at 350 MB resumes from where it
  stopped, guarded by `If-Range`.
- **Verified** — every file is checked against its `sha256` before it replaces
  anything.
- **Atomic replacement** — partial downloads live in `.part` files and are
  renamed into place, so a partial file is never visible.
- **Pinned HTTPS** — the client trusts exactly one self-signed certificate and
  never falls back to an unverified connection.
- **Per-client accounts** — argon2-hashed passwords, optionally bound to the
  client's IP address.
- **Arm window** — an account is accepted only while the operator has armed it,
  so a copied client folder does nothing on another machine.
- **Selective shares** — per-share, per-account access with a `public` set and
  per-client additions/removals; default deny.
- **Sensible ignores** — a built-in set skips VCS, build, cache, and editor
  artifacts (`target/`, `__pycache__/`, `.venv/`, `node_modules/`, `.git/`, …),
  with an optional per-share `.lanpullignore` for overrides. Client runtime files
  (`.lanpull.lock`, `.lanpull.partials.json`) are never distributed.
- **Self-updating client** — `pull.py` refreshes itself from the server, so
  clients need no `git` and no internet access.
- **Auditable** — every request, including rejections, is logged and summarized
  with `lanpull report`.
- **Standard-library client** — the client is one `python3` script.

## 🎬 Demo

Arm the clients on the server, watch the log, then pull on each client.

```console
$ lanpull account arm --all --ttl 15m
armed client-01 for 15m
armed client-02 for 15m

$ lanpull report --since 1h
ACCOUNT    LAST SEEN             HOST          FILES  SIZE      REJECTED
client-01  2026-10-09T10:12:04Z  client-01-pc     42  1.4 GB           0
client-02  2026-10-09T10:11:58Z  <unknown>        17  812.3 MB         0
```

```console
$ ./pull.py
[reports] downloaded: 3 files, 42.1 MB
[reports] unchanged:  39 files
[reports] deleted:    0 files
[reports] errors:     0 files
[media] downloaded: 1 files, 1.8 GB
[media] unchanged:  12 files
[media] deleted:    1 files
[media] errors:     0 files
total: downloaded 4 files, 1.9 GB; deleted 1; errors 0
```

## 🎯 Goals and non-goals

**Goals**

- One explicit, resumable pull from a single server to many clients on a trusted
  LAN — nothing runs in the background.
- Whole-file replace semantics: the mirror matches the share, with no history and
  no rollback.
- A standard-library `python3` client that needs no `sudo`, no `pip`, no `git`,
  and no internet access.
- Per-account, per-share access with default deny, plus an explicit arm window
  around each round.

**Non-goals**

- Not bidirectional: clients never push, and there is no conflict resolution.
- Not version control or backup: no history, deduplication, or restore.
- Not internet-facing or multi-tenant: it assumes a LAN and a trusted operator.
- Not a replacement for Git, Syncthing, or Nextcloud.

<a id="requirements"></a>
## 📋 Requirements

**Server**

- Linux with administrative access, a Rust toolchain, and `systemd`.
- A stable address: a static IP or a DHCP reservation. The address is embedded
  in the certificate, so it must not change while a certificate is in use.

**Clients**

- A stock `python3` (3.11 or newer, standard library only). No `sudo`, no `apt`,
  no `git`, and no internet access are required.

---

<a id="quick-start"></a>
## 🚀 Quick start

The end-to-end lifecycle. Only `make install` and teardown need root; every
`lanpull` command runs as the operator.

### 1. Build and install the server

```bash
git clone <repo> lanpull
cd lanpull
make setup       # Rust target and the quality-gate tooling
make build       # static binary (x86_64-unknown-linux-musl)
make install     # binary + unit + /etc/lanpull + client bundle (escalates as needed)
```

`make` only works with the source tree: it builds and installs, nothing else.
After `make install`, the operator drives the server with the installed
`lanpull` binary, and the configuration is created by the binary itself.

### 2. Create the configuration and certificate

```bash
lanpull init --share default=<share-dir>   # operator; derives SERVER_IP
lanpull cert                               # SAN = SERVER_IP, 127.0.0.1, localhost
```

`lanpull init` derives `SERVER_IP` from the main routing table. It runs as the
operator: `make install` creates `/etc/lanpull` with the operator owner
(`0750`) and the file is written as `0640`. Every `lanpull` command then runs
without `sudo`; only `make install`, `make uninstall`, and `make wipe` need
root. The canonical layout is:

```text
/usr/local/bin/lanpull                  the binary
/etc/lanpull/                           <operator>:<group>, mode 0750
  lanpull.conf                          configuration (<operator>:<group>, 0640)
  lanpull.clients                       accounts (<operator>, 0600)
  lanpull.access.json                   access policy (<operator>, 0600)
  lanpull.networks.json                 network profiles (<operator>, 0600)
/var/lib/lanpull/                       state, owned by the operator
/etc/systemd/system/lanpull.service     unit (reads /etc/lanpull/lanpull.conf)
/etc/polkit-1/rules.d/50-lanpull.rules  lets the operator manage that unit
```

### 3. Declare access and create accounts

```bash
lanpull access public add <share>:**                        # everyone sees the whole share
lanpull access client add <client-name> <share>:<path>      # or one client, one path
lanpull group create <group-name> && lanpull group member add <group-name> <client-name>
lanpull access group add <group-name> <share>:<path>        # grant a path to a group
lanpull access doctor

lanpull account add <client-name> --ip <client-ip> --output <output-dir>
lanpull account export <client-name> --to <dir>             # copy this folder to the client
```

The client is a single self-contained directory. `account add` stages a ready
folder (`pull.py`, `lanpull.conf`, `auth`, `server.crt`) and `account export`
copies it to the client machine; see [Register a client](docs/REFERENCE.md#register-a-client).

> [!IMPORTANT]
> The certificate and at least one access rule must exist before an account is
> created (an account with no rules is rejected); a manifest must exist before
> the first pull. The server refuses to start (`serve`) without accounts and a
> certificate.

### 4. Build manifests and serve

```bash
lanpull share rescan       # or: lanpull access apply
lanpull service start      # no sudo: make install adds the polkit rule
lanpull service logs -n 50 --no-follow
```

`make install` also adds the operator to `systemd-journal` so `service logs`
works without `sudo`; a session created before the install may need `sg
systemd-journal -c ...`, which the CLI retries automatically.

> [!WARNING]
> `serve` binds to `0.0.0.0` by default. Restrict access to the LAN with the
> host firewall.

### 5. Arm the window and pull

```bash
lanpull account arm --all --ttl 15m
# on the client, from its folder:
./pull.py --check
./pull.py
```

> [!IMPORTANT]
> The arm window is the network-side barrier: without it an account's requests
> are rejected with `401`. `local` (self-share) accounts are exempt.

### 6. Inspect and close the window

```bash
lanpull status --arm            # remaining time per account
lanpull report --since 1h
lanpull account disarm --all    # or: lanpull account disarm <client-name>...
```

### 7. Later rounds

Edit the share, then rescan and re-arm, and pull again on each client:

```bash
lanpull share rescan && lanpull account arm --all --ttl 15m
```

`share rescan` rebuilds the per-share and per-account manifests. Any command that
changes accounts or the policy regenerates them automatically, so an explicit
`rescan` is only needed after you edit files in a share by hand.

---

<a id="security-model"></a>
## 🔒 Security model

Access is controlled by four per-request checks:

1. a per-client account password (argon2, verified in constant time);
2. if the account has a registered IP, the request must come from it;
3. the account must be armed by the operator for the current window (a `local`
   self-share account is exempt);
4. the requested share and path must be allowed by the account's access rules.

For an IP-bound account these checks stop a copied client folder from being used
on another machine. For an account without an IP binding, the `arm` window is the
only barrier on the network side, while the access mapping limits what any
account can see at all (a `403` otherwise). Every request is logged, and
`lanpull report` shows who pulled what and any rejected attempts.

> [!WARNING]
> **What this does not do.** It does not protect data already mirrored on a
> compromised client, and a determined attacker on the same subnet could steal a
> registered IP — or use an unbound account — during the short `arm` window.
> Credentials and the certificate live in files and are never copy-proof.
> Protecting the mirrored data itself is an OS concern: full-disk encryption,
> screen locking, and separate accounts. Access should also be limited to the
> LAN by the host firewall, since `serve` binds to `0.0.0.0` by default.

To report a vulnerability, follow [docs/SECURITY.md](docs/SECURITY.md).

## 📁 Repository layout

```text
client/     # Python client, config examples, and Python tooling
crates/     # Rust workspace (core, store, http, cli)
config/     # server configuration examples
systemd/    # service unit
Makefile    # build, install, and the shared gate
```

## 🛠️ Development

The Makefile keeps the project-specific build, install, test, client, and
end-to-end operations. The quality gate is an operator-owned private workflow
and is not part of this repository.

```bash
make doctor          # toolchain and service status
cargo test --locked --workspace   # Rust test suite
make -C client test               # Python client tests
make dast            # TLS/HTTP probes (needs testssl.sh; dev-only)
make load / soak     # concurrent loopback clients (periodic)
make test-musl       # the suite against the musl target (periodic)
make release-check   # rehearse the release layout from the working tree
make release-repro   # build the archive twice and compare the hashes
```

`scripts/e2e.sh`, `scripts/gate-e2e.sh`, `scripts/gate-cli-test.sh`, and
`scripts/guard_test.sh` remain project tests and are invoked by the private
gate; the dependency rule is contract data (`[forbid]`) enforced by the
shared `architecture-deps` gate.

## Verifying a release

Every release ships `SHA256SUMS` signed with the minisign key whose public
half is `release.pub` in this repository. Authenticity needs no kantei and no
source checkout: a standalone `rsign` verifies the checksum list, and the
checksum ties the archive to it.

```sh
# fingerprints: compare the comment of release.pub against this literal
rsign verify -P RWR0dCo/FGKJq549mWA6GjtI2MGxs+A5gP3pDOky6AVFnYRF4vLDjepr SHA256SUMS
sha256sum -c SHA256SUMS
```

Without `rsign`, `sha256sum -c SHA256SUMS` still checks integrity, but a
checksum file travels over the same channel as the archive and proves nothing
about who built it.

`make setup` installs the Rust target. There is intentionally **no hosted CI**;
the release workflow requires an external gate receipt (`GATE_RECEIPT`).

---

## 📦 Releases

Release archives are built from a tagged commit with `make release` and
attached to a GitHub Release (draft first). The 1.0.0 tag and its GitHub
Release were withdrawn before publication; the next release is built from a
fresh tagged commit. The contents, checksum, signature, and verification steps
are in [docs/RELEASE.md](docs/RELEASE.md).

---

<a id="troubleshooting"></a>
## 🩺 Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| `ERROR: account <name> is not armed (401)` | Run `lanpull account arm <name> --ttl 15m` on the server, then retry. |
| `ERROR: account <name> is not allowed from this address (401)` | The account is IP-bound and the machine is not at its registered address. Re-add it without `--ip`, or use the registered address. |
| `ERROR: server certificate does not match server.crt` | Copy the current `server.crt` to the client. |
| `ERROR: server has no manifest; ask the operator to run 'lanpull share rescan'` | Run `lanpull share rescan` on the server. |
| `ERROR: no credentials in <client-folder>/auth` | The staged `auth` file is missing; re-export the account folder. |
| `ERROR: share not configured: <share>` | The client's `lanpull.conf` has no `MIRROR_<share>` entry for that share. |
| Stale files are not removed | A normal pull deletes only files lanpull delivered earlier; answer the prompt, use `--delete`, or use `--mirror`. |
| `ERROR: another pull is already running` | A second pull for the same destination was refused by the lock file. |
| `lanpull status` warns the manifest is stale | Files in the share are newer than the manifest; run `lanpull share rescan`. |
| `ERROR: refusing to use an unsafe mirror path: <dir>` | The client refuses a `MIRROR_<share>` that resolves to `/`; point it at a real directory. |
| `warning: unrecognized configuration key: <key>` | A typo in `/etc/lanpull/lanpull.conf`; fix the key. |

More symptoms and every command flag are in [docs/REFERENCE.md](docs/REFERENCE.md).

---

## 🤝 Contributing

Bug reports, ideas, and patches are welcome; the guidelines are in
[docs/CONTRIBUTING.md](docs/CONTRIBUTING.md). Run the private gate before opening a
pull request.

## 📄 License

MIT — see [LICENSE](LICENSE).

---

<div align="center">

**© 2026 Star-Barsuk**

</div>
