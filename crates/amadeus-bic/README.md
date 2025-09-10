# amadeus-bic

Built‑in contracts (skeleton) implemented on top of `rocksv10::Txn`.

- Coin
  - `transfer(&mut Txn, from, to, symbol, amount)`
  - `balance_of(&Txn, who, symbol) -> Amount9`
  - ASCII amounts (9‑dec). Symbols validated as `A–Z`, 3–10 chars.
- Contract
  - `deploy(&mut Txn, caller, wasm)` and `bytecode_of(&Txn, account)`
- Epoch: reserved for read‑only hooks (not implemented in PoC).

Keys use canonical full‑pk hex via `amadeus_types::keys::*_for`.
