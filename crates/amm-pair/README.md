# amm-pair

Constant‑product AMM PoC contract built with `amadeus-wasm-abi`.

- Entrypoints (VanillaSer args):
  - `init([symbol_b])`
  - `add_liquidity([amount_ama, amount_b]) -> [lp_minted]`
  - `swap_exact_in([amount_in, "AMA→TKN"|"TKN→AMA"]) -> [amount_out]`
  - `remove_liquidity([lp_amount]) -> [out_ama, out_b]`
- Storage (binary keys): `wasm:<self_pk>:amm:symbol_b|reserves|lp_total|lp:<caller>`
- Coin transfers via built‑ins (caller→self, self→caller).

Build: `cargo build -p amm-pair --target wasm32-unknown-unknown --release`.
