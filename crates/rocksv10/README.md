# rocksv10

Deterministic, in‑memory RocksDB v10‑style wrapper.

- Column families: see `Cf` enum (`ContractState`, `Muts`, etc.).
- Transactions: `DB::open_in_memory().txn()` → `Txn` with `get/put/del/prefix`.
- Commit returns a `Vec<Mut>`; rollback discards overlay.

Used by the executor and built‑ins for PoC state and mutation capture.
