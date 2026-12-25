# Agent guide for this plugin

This repository is a plugin for [Soulshale](https://github.com/hthoene/soulshale), a Minecraft
Java server. Before you change anything, read the guide
[Building plugins with an AI agent](https://github.com/hthoene/soulshale/blob/dev/docs/plugins-agents.md).
It explains owners and threads, where to look up events and functions, and the rules below
with examples.

## This plugin

- Kind: native (Rust)
- Oldest Soulshale release supported: `v0.1.0-beta.39+mc26.4.1` (the SDK is pinned to it in
  `Cargo.toml`)
- Build: `cargo build --release`; `scripts/package.sh` writes the `.soul` package
- Test: `cargo test` for the logic; on a local server with
  [soulshale-bots](https://github.com/hthoene/soulshale-bots), with soulshale-placeholders and a
  shop that uses the economy service installed, and players in two worlds
- Licences: after every change of `Cargo.lock` or `rust-toolchain.toml` run
  `scripts/third-party-licenses.py` (Python 3) and commit `THIRD_PARTY_LICENSES`
- The plugin is a rebuild of [EssentialsX](https://github.com/EssentialsX/Essentials) and is
  GPL-3.0-or-later. Keep the credit in the README.

## Layout

| Where | What |
|---|---|
| `src/lib.rs` | Start and registration, nothing else |
| `src/logic/` | Rules without SDK calls, unit-tested; knows none of the other parts |
| `src/commands/` | One file per feature |
| `src/events.rs` | Joining, leaving, dying, damage |
| `src/game/` | What commands, events and providers share: players, places, teleports, open money, the richest |
| `src/messages.rs` | Every text a player reads: prefix, colours, clickable parts |
| `src/sounds.rs` | The sounds |
| `src/economy.rs` | Soulshale's economy service |
| `src/placeholders.rs` | The placeholder API |
| `src/tools.rs`, `src/tools/` | The functions for AI agents (`soulbasics:tools`); what each one is stands in `src/logic/tools.rs` |
| `src/storage.rs`, `src/storage/` | The only module that loads and saves |
| `lang/` | Texts per language; English is always there |
| `config.toml`, `kits.toml` | Default config and kits |

A new feature gets a file of its own.

## Code rules

- Everything in the repository is in English: code, names, comments, logs, docs, commit messages.
  Translations in `lang/` are the only exception.
- Rust edition 2024; `rust-toolchain.toml` and the SDK tag follow the supported Soulshale release.
- At most 400 lines per file and 80 per function, tests not counted.
- Before handing over: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test`.
- No `unwrap`, `expect` or `panic` outside tests. Return errors and log them so that they can be
  understood.
- `unsafe` only where the SDK hands out a borrowed ABI string, with a `SAFETY` comment.
- Never block the server: files, databases and the internet belong in the background. The one
  exception is the single `write` that records a change before it counts. Hold no lock of your own
  across a call into the server.
- No dupes: take items or money first, check that it worked, then give.
- Money is whole cents (`i64`), never floating point; `f64` only at the economy service.
- Unit tests for all logic, and a run on a test server.
- Dependencies only when really needed, with a fitting licence, a fixed version and `Cargo.lock` in
  the repository.
- Never: credentials in the code, dead code, copied blocks.

## Rules of the platform

- **Look it up, don't guess.** Check every API in the SDK source or `cargo doc --open`.
- **No main thread.** Callbacks run on the owner of their subject with a context valid only
  during the call.
- **No panics on input.** Check lengths and ranges of everything from players, commands, configs
  and files.
- **Fail closed.** A data file that cannot be read stops the plugin; it never starts with empty
  accounts.
- **Least rights.** Permission nodes with safe defaults; register only `soulbasics.*` nodes.
- **Compatibility.** SemVer, a changelog entry per release. Keep the data format, commands,
  permissions and config keys.
- **Keep the docs true.** README and `docs/`.
