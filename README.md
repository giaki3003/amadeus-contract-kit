# Amadeus Rust Workspace

Modular, deterministic WASM execution for Amadeus with a minimal set of built‑ins and a PoC AMM.

**Crates Overview**
- `crates/amadeus-types` — Shared types (`Pk`, `Amount9`, `TxContext`), ASCII amount codec, VanillaSer, key builders (full‑pk hex).
- `crates/rocksv10` — Deterministic, in‑memory RocksDB v10‑style API with transactions and mutation logs.
- `crates/amadeus-wasm-abi` — Contract‑side `env` ABI (imports) + safe helpers and built‑in call helpers.
- `crates/amadeus-wasm-executor` — Wasmer‑based executor with metering and strict module validation.
- `crates/amadeus-bic` — Built‑ins (Coin: transfer/balance; Contract: deploy/bytecode).
- `crates/amadeus-exec` — Orchestration: runs contracts, exposes built‑ins, supports cross‑contract calls.
- `crates/amm-pair` — Constant‑product AMM PoC contract.
- `crates/exec-harness` — Tiny CLI harness to run the AMM contract end‑to‑end on an in‑memory DB.

**Build & Test**
- Build everything: `cargo build` (default enables Wasmer metering).
- Run tests: `cargo test`.
- Build AMM wasm: `cargo build -p amm-pair --target wasm32-unknown-unknown --release`.

**Quickstart (AMM PoC)**
- Run the harness (seeds balances, init → add → swap → remove):
  - `cargo run -p exec-harness -- target/wasm32-unknown-unknown/release/amm_pair.wasm`
  - Optional gas limit: `FUEL=20000000 cargo run -p exec-harness -- <wasm>`

**Design Notes**
- Keys use canonical full‑pk hex via `amadeus_types::keys::*_for` helpers.
- Amounts are 9‑decimal ASCII integers (`Amount9 = u128`).
- Executor enforces: only `env` imports, single memory, no floats, no start section; gas metering per instruction + host ops.
