# Open Home SDK

The shared part of Open Home and its plugins. What it is for is in [README.md](README.md), the design is in the [architecture of Open Home](https://github.com/ossa-org/open-home/blob/main/ARCHITECTURE.md).

## Map

Nested `AGENTS.md` files hold area rules and the closest one wins. This repo has none.

| Path | What | Stack | Skill | Risk |
| --- | --- | --- | --- | --- |
| `crates/protocol` | Things, access, messages, the peer on a socket | Rust | | contract, auth |
| `crates/documents` | Storage and archives | Rust | | contract, secrets |
| `crates/plugin` | What a plugin links against | Rust | | contract |

## Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

## Rules

**Name no kind of device.** Words such as `light` are suggestions in `words.rs`, and code never branches on them. A shared word has no dot, a word of a plugin has one.

**Change the protocol by adding.** An older plugin keeps working. A change that breaks one raises `PROTOCOL`. A line in `crates/protocol/tests/protocol_1.rs` is never changed, and a new field or message gets its own.

**Read what comes later.** An unknown word, field or size is left out and never hides the thing. An unknown level or target is refused. A public type that can grow is `#[non_exhaustive]` and has methods to fill it.

**Keep old archives readable.** A change of the format comes with a test that reads the one before.

**Run every store through the contract test.** It is `contract.rs` in `crates/documents`.

**Do not comment code.** Documentation comments on functions, types and modules are fine. Enum variants, fields, and lines inside a body get none.

## Boundaries

Do not print or commit a password, a database or an archive.

## Git

Commit only when the person asks. Use a conventional commit subject.
