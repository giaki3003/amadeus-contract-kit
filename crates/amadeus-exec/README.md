# amadeus-exec

Orchestrates contract execution over `rocksv10::DB` transactions and exposes built‑ins.

- API: `Orchestrator::apply(&DB, TxContext, code, func, args) -> Result<(ExecOutput, Vec<Mut>), ExecError>`
- Built‑ins (via host):
  - Coin: caller→self and self→to transfer; balance_of
  - Contract: deploy
- Cross‑contract calls: depth‑limited (32), caller/self flip, errors bubble and revert the tx.
- Rollback semantics: any trap/gas error rolls back the transaction.

See tests under `tests/` for cross‑contract, reentrancy, and gas behavior.
