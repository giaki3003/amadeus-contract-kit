# amadeus-wasm-abi

Contract‑side ABI for importing `env` from the host, with safe wrappers and helpers.

- Raw imports in `env::*` (e.g., `kv_get`, `kv_put`, `call_builtin`, `call_contract`, `read_buf`).
- Safe API in `api`: idiomatic wrappers for the imports.
- Built‑ins in `builtin`: helpers for coin transfer/balance and contract deploy using VanillaSer.
- Helpers in `helpers`: namespaced key builders under `wasm:<self_pk>:<ns>:...`.

Entrypoints expected by the host: export `amadeus_call(func_ptr, func_len, args_ptr, args_len) -> i32`.
