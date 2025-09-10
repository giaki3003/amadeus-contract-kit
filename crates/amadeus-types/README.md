# amadeus-types

Shared primitives and lightweight codecs used by executor, built‑ins, and contracts.

- Types: `Pk([u8;48])`, `Amount9 = u128`, `TxContext`.
- Codecs: `ascii_amount` (9‑dec integers), `vser` (VanillaSer list/map/bytes/int).
- Keys: canonical full‑pk hex builders:
  - `keys::coin_balance_key_for(&Pk, symbol)`
  - `keys::contract_bytecode_key_for(&Pk)`
- Constants: AMM fee params, etc.

Contract builds can enable `no_std` with the `contract` feature.
