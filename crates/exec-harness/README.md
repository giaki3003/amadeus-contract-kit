# exec-harness

Tiny CLI harness to run a WASM contract end‑to‑end on an in‑memory DB.

- Seeds a signer with `AMA`/`TKN`, deploys AMM, runs: `init → add_liquidity → swap_exact_in → remove_liquidity`.
- Prints gas and mutation hash for each step.

Usage
- Build AMM: `cargo build -p amm-pair --target wasm32-unknown-unknown --release`
- Run: `cargo run -p exec-harness -- target/wasm32-unknown-unknown/release/amm_pair.wasm`
- Set fuel: `FUEL=20000000 cargo run -p exec-harness -- <wasm>`
