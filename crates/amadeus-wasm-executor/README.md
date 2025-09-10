# amadeus-wasm-executor

Deterministic WASM executor (Wasmer + Cranelift) with gas metering and a pluggable `Host`.

- Validates modules: only `env` imports, exactly one (unshared) memory, no float ops, no start section.
- Metering: per‑instruction plus host‑operation costs (see `gas::Schedule`).
- Host ABI (import names):
  - `kv_get`, `kv_put`, `kv_del`, `scan_prefix`
  - `call_builtin`, `call_contract`
  - `read_buf`, `scratch_len`, `ret_set`, `gas`, `log`, `caller_pk`, `origin_pk`, `self_pk`, plus entry/tx context getters
- Entry: tries `amadeus_call(f_ptr,f_len,a_ptr,a_len)`; falls back to `amadeus_init(args)` or `amadeus_entry()`.

Example: `Executor::<MyHost>::new().execute(code, "func", args, &mut host, Some(fuel))`.
