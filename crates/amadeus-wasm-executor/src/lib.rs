//! Deterministic WASM executor skeleton with host trait.
use amadeus_types::TxContext;

#[derive(Debug)]
pub enum GasError {
    OOM,
    Exhausted,
}

#[derive(Debug)]
pub enum ExecError {
    Abort(&'static str),
    Gas(GasError),
    Unimplemented,
}

#[derive(Debug, Clone)]
pub enum BuiltinCall {
    CoinTransfer,
    CoinBalance,
    ContractDeploy,
    EpochQuery, /* ... */
}

pub trait Host {
    // Context
    fn ctx(&self) -> &TxContext;
    fn charge_gas(&mut self, amount: u64) -> Result<(), GasError>;
    fn emit_log(&mut self, bytes: &[u8]);

    // Storage (byte keys)
    fn kv_get(&mut self, key: &[u8]) -> Option<Vec<u8>>;
    fn kv_put(&mut self, key: &[u8], val: &[u8]);
    fn kv_del(&mut self, key: &[u8]);
    fn kv_scan_prefix(&mut self, prefix: &[u8], limit: u32) -> Vec<(Vec<u8>, Vec<u8>)>;

    // Built-ins
    fn call_builtin(&mut self, call: BuiltinCall, input: &[u8]) -> Result<Vec<u8>, ExecError>;

    // Cross-contract
    fn call_contract(
        &mut self,
        callee_pk: [u8; 48],
        func: &str,
        args: &[u8],
    ) -> Result<Vec<u8>, ExecError>;
}

#[derive(Debug, Default, Clone)]
pub struct ExecOutput {
    pub ret: Vec<u8>,
    pub logs: Vec<Vec<u8>>,
    pub gas_used: u64,
}

pub struct Executor<H: Host> {
    _marker: std::marker::PhantomData<H>,
}

impl<H: Host> Executor<H> {
    pub fn new() -> Self {
        Self {
            _marker: std::marker::PhantomData,
        }
    }

    fn validate_module(code: &[u8]) -> Result<(), ExecError> {
        use wasmer::wasmparser::{Operator, Parser, Payload, TypeRef};
        let mut only_env_imports = true;
        let mut mem_count: u32 = 0;
        let mut shared_memory = false;
        let mut has_floats = false;
        let mut start_fn: Option<u32> = None;

        for payload in Parser::new(0).parse_all(code) {
            match payload.map_err(|_| ExecError::Abort("invalid_module"))? {
                Payload::ImportSection(rdr) => {
                    for imp in rdr {
                        let imp = imp.map_err(|_| ExecError::Abort("invalid_module"))?;
                        if imp.module != "env" {
                            only_env_imports = false;
                        }
                        if let TypeRef::Memory(mt) = imp.ty {
                            mem_count = mem_count.saturating_add(1);
                            if mt.shared {
                                shared_memory = true;
                            }
                        }
                    }
                }
                Payload::MemorySection(rdr) => {
                    for mt in rdr {
                        let mt = mt.map_err(|_| ExecError::Abort("invalid_module"))?;
                        mem_count = mem_count.saturating_add(1);
                        if mt.shared {
                            shared_memory = true;
                        }
                    }
                }
                Payload::CodeSectionEntry(body) => {
                    let mut ops = body
                        .get_operators_reader()
                        .map_err(|_| ExecError::Abort("invalid_module"))?;
                    while let Ok(op) = ops.read() {
                        match op {
                            Operator::F32Add
                            | Operator::F32Sub
                            | Operator::F32Mul
                            | Operator::F32Div
                            | Operator::F32Const { .. }
                            | Operator::F64Add
                            | Operator::F64Sub
                            | Operator::F64Mul
                            | Operator::F64Div
                            | Operator::F64Const { .. }
                            | Operator::F32Abs
                            | Operator::F32Neg
                            | Operator::F32Sqrt
                            | Operator::F64Abs
                            | Operator::F64Neg
                            | Operator::F64Sqrt
                            | Operator::F32Eq
                            | Operator::F32Ne
                            | Operator::F32Lt
                            | Operator::F32Gt
                            | Operator::F32Le
                            | Operator::F32Ge
                            | Operator::F64Eq
                            | Operator::F64Ne
                            | Operator::F64Lt
                            | Operator::F64Gt
                            | Operator::F64Le
                            | Operator::F64Ge
                            | Operator::I32TruncF32S
                            | Operator::I32TruncF32U
                            | Operator::I32TruncF64S
                            | Operator::I32TruncF64U
                            | Operator::I64TruncF32S
                            | Operator::I64TruncF32U
                            | Operator::I64TruncF64S
                            | Operator::I64TruncF64U
                            | Operator::F32ConvertI32S
                            | Operator::F32ConvertI32U
                            | Operator::F32ConvertI64S
                            | Operator::F32ConvertI64U
                            | Operator::F64ConvertI32S
                            | Operator::F64ConvertI32U
                            | Operator::F64ConvertI64S
                            | Operator::F64ConvertI64U
                            | Operator::F32DemoteF64
                            | Operator::F64PromoteF32 => {
                                has_floats = true;
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                Payload::StartSection { func, .. } => {
                    start_fn = Some(func);
                }
                _ => {}
            }
        }

        if !only_env_imports {
            return Err(ExecError::Abort("invalid_module"));
        }
        if mem_count != 1 {
            return Err(ExecError::Abort("invalid_module"));
        }
        if shared_memory {
            return Err(ExecError::Abort("invalid_module"));
        }
        if has_floats {
            return Err(ExecError::Abort("invalid_module"));
        }

        if start_fn.is_some() {
            return Err(ExecError::Abort("invalid_module"));
        }

        Ok(())
    }

    pub fn execute(
        &self,
        code: &[u8],
        func: &str,
        args: &[u8],
        host: &mut H,
        fuel_limit: Option<u64>,
    ) -> Result<ExecOutput, ExecError> {
        #[cfg(feature = "with-wasmer-metering")]
        {
            use std::sync::Arc;
            use wasmer::imports;
            use wasmer::sys::{CompilerConfig, EngineBuilder};
            use wasmer::wasmparser::Operator;
            use wasmer::{AsStoreMut, AsStoreRef};
            use wasmer::{
                Function, FunctionEnv, FunctionEnvMut, Instance, Module, Store, TypedFunction,
            };
            use wasmer::{Memory, Pages};
            use wasmer_compiler_cranelift::Cranelift;
            use wasmer_middlewares::metering::{get_remaining_points, MeteringPoints};
            use wasmer_middlewares::Metering;

            struct ExecState {
                host: *mut (),
                scratch: Vec<u8>,
                mem: Option<Memory>,
            }
            unsafe impl Send for ExecState {}

            // Cost function: 1 per instruction (simple baseline)
            let cost_fn = |op: &Operator| -> u64 {
                match op {
                    Operator::Nop
                    | Operator::Drop
                    | Operator::Block { .. }
                    | Operator::Loop { .. } => 0,
                    _ => 1,
                }
            };
            let limit = fuel_limit.unwrap_or(50_000_000);
            let metering = Arc::new(Metering::new(limit, cost_fn));
            let mut cfg = Cranelift::default();
            cfg.push_middleware(metering);
            let mut store: Store = Store::new(EngineBuilder::new(cfg));

            // Prepare env and state
            let state = ExecState {
                host: (host as *mut H) as *mut (),
                scratch: Vec::new(),
                mem: None,
            };
            let env = FunctionEnv::new(&mut store, state);
            // Host pointer is stored in ExecState; closures access it via env.data().host

            // Helpers to read/write memory
            fn read_mem(
                env: &mut FunctionEnvMut<ExecState>,
                ptr: u32,
                len: u32,
            ) -> Option<Vec<u8>> {
                let store = env.as_store_ref();
                let mem = env.data().mem.as_ref()?;
                let view = mem.view(&store);
                let start = ptr as usize;
                let mut out = vec![0u8; len as usize];
                if view.read(start.try_into().unwrap(), &mut out).is_err() {
                    return None;
                }
                Some(out)
            }
            fn write_mem(env: &mut FunctionEnvMut<ExecState>, ptr: u32, bytes: &[u8]) -> bool {
                let mem_opt = { env.data().mem.as_ref().cloned() };
                let store = env.as_store_mut();
                let mem = match mem_opt {
                    Some(m) => m,
                    None => return false,
                };
                let view = mem.view(&store);
                let start = ptr as usize;
                view.write(start.try_into().unwrap(), bytes).is_ok()
            }

            #[inline]
            fn host_mut<'a, H: Host>(env: &'a mut FunctionEnvMut<ExecState>) -> &'a mut H {
                let hp = env.data().host as *mut H;
                unsafe { &mut *hp }
            }
            #[inline]
            fn charge_gas<H: Host>(env: &mut FunctionEnvMut<ExecState>, amount: u64) -> bool {
                host_mut::<H>(env).charge_gas(amount).is_ok()
            }
            #[inline]
            fn set_scratch(env: &mut FunctionEnvMut<ExecState>, bytes: Vec<u8>) {
                env.data_mut().scratch = bytes;
            }

            // Link host functions
            let import_object = imports! {
                "env" => {
                    "kv_get" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, k_ptr: u32, k_len: u32| -> i32 {
                        let key = match read_mem(&mut env, k_ptr, k_len) { Some(k) => k, None => return -1 };
                        let gas = gas::Schedule::KV_GET_BASE + gas::Schedule::KEY_PER_BYTE * key.len() as u64;
                        if !charge_gas::<H>(&mut env, gas) { return -2; }
                        let val = host_mut::<H>(&mut env).kv_get(&key);
                        env.data_mut().scratch.clear();
                        if let Some(v) = val { env.data_mut().scratch.extend_from_slice(&v); 1 } else { 0 }
                    }),
                    "kv_put" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, k_ptr: u32, k_len: u32, v_ptr: u32, v_len: u32| -> i32 {
                        let key = match read_mem(&mut env, k_ptr, k_len) { Some(k) => k, None => return -1 };
                        let val = match read_mem(&mut env, v_ptr, v_len) { Some(v) => v, None => return -1 };
                        let gas = gas::Schedule::KV_PUT_BASE + gas::Schedule::KEY_PER_BYTE * key.len() as u64 + gas::Schedule::VAL_PER_BYTE * val.len() as u64;
                        if !charge_gas::<H>(&mut env, gas) { return -2; }
                        host_mut::<H>(&mut env).kv_put(&key, &val);
                        0
                    }),
                    "kv_del" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, k_ptr: u32, k_len: u32| -> i32 {
                        let key = match read_mem(&mut env, k_ptr, k_len) { Some(k) => k, None => return -1 };
                        let gas = gas::Schedule::KV_DEL_BASE + gas::Schedule::KEY_PER_BYTE * key.len() as u64;
                        if !charge_gas::<H>(&mut env, gas) { return -2; }
                        host_mut::<H>(&mut env).kv_del(&key);
                        0
                    }),
                    "scan_prefix" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, p_ptr: u32, p_len: u32, limit: u32| -> i32 {
                        let p = match read_mem(&mut env, p_ptr, p_len) { Some(p) => p, None => return -1 };
                        let pairs = host_mut::<H>(&mut env).kv_scan_prefix(&p, limit);
                        let mut packed = Vec::with_capacity(8 + pairs.iter().map(|(k,v)| 8 + k.len() + v.len()).sum::<usize>());
                        packed.extend_from_slice(&(pairs.len() as u32).to_le_bytes());
                        for (k,v) in pairs {
                            packed.extend_from_slice(&(k.len() as u32).to_le_bytes());
                            packed.extend_from_slice(&(v.len() as u32).to_le_bytes());
                            packed.extend_from_slice(&k);
                            packed.extend_from_slice(&v);
                        }
                        set_scratch(&mut env, packed);
                        0
                    }),
                    "call_builtin" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, op: u32, in_ptr: u32, in_len: u32| -> i32 {
                        let input = match read_mem(&mut env, in_ptr, in_len) { Some(v) => v, None => return -1 };
                        if !charge_gas::<H>(&mut env, gas::Schedule::CALL_BUILTIN_BASE) { return -2; }
                        let call = match op { 0|1 => BuiltinCall::CoinTransfer, 2 => BuiltinCall::CoinBalance, 3 => BuiltinCall::ContractDeploy, _ => BuiltinCall::EpochQuery };
                        match host_mut::<H>(&mut env).call_builtin(call, &input) {
                            Ok(bytes) => { set_scratch(&mut env, bytes); 0 }
                            Err(_) => -3,
                        }
                    }),
                    "call_contract" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, pk_ptr: u32, f_ptr: u32, f_len: u32, a_ptr: u32, a_len: u32| -> i32 {
                        let pk = match read_mem(&mut env, pk_ptr, 48) { Some(v) if v.len()==48 => v, _ => return -1 };
                        let mut pk_arr = [0u8; 48]; pk_arr.copy_from_slice(&pk);
                        let func = match read_mem(&mut env, f_ptr, f_len) { Some(v) => match String::from_utf8(v) { Ok(s) => s, Err(_) => return -1 }, None => return -1 };
                        let args = match read_mem(&mut env, a_ptr, a_len) { Some(v) => v, None => return -1 };
                        if !charge_gas::<H>(&mut env, gas::Schedule::CALL_CONTRACT_BASE) { return -2; }
                        match host_mut::<H>(&mut env).call_contract(pk_arr, &func, &args) {
                            Ok(bytes) => { set_scratch(&mut env, bytes); 0 }
                            Err(_) => -3,
                        }
                    }),
                    "read_buf" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, out_ptr: u32, max_len: u32| -> u32 {
                        let to_copy = std::cmp::min(env.data().scratch.len(), max_len as usize);
                        let owned = { let s = &env.data().scratch; s[..to_copy].to_vec() };
                        if !write_mem(&mut env, out_ptr, &owned) { return 0; }
                        to_copy as u32
                    }),
                    "scratch_len" => Function::new_typed_with_env(&mut store, &env, |env: FunctionEnvMut<ExecState>| -> u32 {
                        env.data().scratch.len() as u32
                    }),
                    "ret_set" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, ptr: u32, len: u32| -> i32 {
                        let bytes = match read_mem(&mut env, ptr, len) { Some(v) => v, None => return -1 };
                        set_scratch(&mut env, bytes); 0
                    }),
                    "gas" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, amount: i64| -> i32 {
                        if charge_gas::<H>(&mut env, amount as u64) { 0 } else { -1 }
                    }),
                    "log" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, ptr: u32, len: u32| {
                        if let Some(bytes) = read_mem(&mut env, ptr, len) { host_mut::<H>(&mut env).emit_log(&bytes); }
                    }),
                    "caller_pk" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, out_ptr: u32| -> i32 {
                        let pk = host_mut::<H>(&mut env).ctx().caller.0;
                        if write_mem(&mut env, out_ptr, &pk) { 0 } else { -1 }
                    }),
                    "origin_pk" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, out_ptr: u32| -> i32 {
                        let pk = host_mut::<H>(&mut env).ctx().origin.0;
                        if write_mem(&mut env, out_ptr, &pk) { 0 } else { -1 }
                    }),
                    "self_pk" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, out_ptr: u32| -> i32 {
                        let pk = host_mut::<H>(&mut env).ctx().self_pk.0;
                        if write_mem(&mut env, out_ptr, &pk) { 0 } else { -1 }
                    }),
                    // Optional entry/tx info
                    "entry_height" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>| -> i64 {
                        host_mut::<H>(&mut env).ctx().height as i64
                    }),
                    "entry_epoch" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>| -> i64 {
                        host_mut::<H>(&mut env).ctx().epoch as i64
                    }),
                    "entry_prev_hash" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, out_ptr: u32| -> i32 {
                        let h = host_mut::<H>(&mut env).ctx().entry_prev_hash;
                        if write_mem(&mut env, out_ptr, &h) { 0 } else { -1 }
                    }),
                    "entry_slot" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>| -> i64 {
                        host_mut::<H>(&mut env).ctx().entry_slot as i64
                    }),
                    "entry_prev_slot" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>| -> i64 {
                        host_mut::<H>(&mut env).ctx().entry_prev_slot as i64
                    }),
                    "entry_signer" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, out_ptr: u32| -> i32 {
                        let pk = host_mut::<H>(&mut env).ctx().entry_signer.0;
                        if write_mem(&mut env, out_ptr, &pk) { 0 } else { -1 }
                    }),
                    "tx_index" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>| -> i32 {
                        host_mut::<H>(&mut env).ctx().tx_index as i32
                    }),
                    "tx_nonce" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>| -> i64 {
                        host_mut::<H>(&mut env).ctx().tx_nonce.map(|v| v as i64).unwrap_or(-1)
                    }),
                    "attached_funds" => Function::new_typed_with_env(&mut store, &env, |mut env: FunctionEnvMut<ExecState>, sp: u32, sc: u32, ap: u32, ac: u32| -> i32 {
                        let ctx_owned = { host_mut::<H>(&mut env).ctx().clone() };
                        let (sym_vec, amt_vec) = match (ctx_owned.attached_symbol, ctx_owned.attached_amount) {
                            (Some(s), Some(a)) => (s.0.as_bytes().to_vec(), amadeus_types::ascii_amount::encode(a)),
                            _ => return 0,
                        };
                        let sym_bytes = &sym_vec[..std::cmp::min(sym_vec.len(), sc as usize)];
                        let amt_bytes = &amt_vec[..std::cmp::min(amt_vec.len(), ac as usize)];
                        if !write_mem(&mut env, sp, sym_bytes) { return 0; }
                        if !write_mem(&mut env, ap, amt_bytes) { return 0; }
                        1
                    }),
                }
            };

            // Validate, compile and instantiate
            Self::validate_module(code)?;
            let module =
                Module::new(&store, code).map_err(|_| ExecError::Abort("invalid_module"))?;
            let instance = Instance::new(&mut store, &module, &import_object)
                .map_err(|_| ExecError::Abort("instantiate"))?;

            // Initialize memory in env
            let memory = instance
                .exports
                .get_memory("memory")
                .map_err(|_| ExecError::Abort("no_memory"))?;
            {
                let env_data = env.as_mut(&mut store);
                env_data.mem = Some(memory.clone());
            }

            // Append func/args to end of current memory and pass pointers
            let old_bytes = memory.view(&store).data_size() as usize;
            let total = func.len() + args.len();
            let need = old_bytes + total;
            if need > old_bytes {
                let grow_bytes = need - old_bytes;
                let grow_pages = grow_bytes.div_ceil(65536) as u32;
                let _ = memory.grow(&mut store, Pages(grow_pages));
            }
            // write bytes
            {
                let view = memory.view(&store);
                let _ = view.write((old_bytes).try_into().unwrap(), func.as_bytes());
                let _ = view.write((old_bytes + func.len()).try_into().unwrap(), args);
            }
            let func_ptr = old_bytes as u32;
            let args_ptr = (old_bytes + func.len()) as u32;

            // Call entrypoint
            let rc = if let Ok(f) = instance.exports.get_function("amadeus_call") {
                let typed: TypedFunction<(i32, i32, i32, i32), i32> =
                    f.typed(&store).map_err(|_| ExecError::Abort("type"))?;
                match typed.call(
                    &mut store,
                    func_ptr as i32,
                    func.len() as i32,
                    args_ptr as i32,
                    args.len() as i32,
                ) {
                    Ok(v) => v,
                    Err(_) => return Err(ExecError::Abort("trap_runtime")),
                }
            } else if let Ok(f) = instance.exports.get_function("amadeus_init") {
                let typed: TypedFunction<(i32, i32), i32> =
                    f.typed(&store).map_err(|_| ExecError::Abort("type"))?;
                match typed.call(&mut store, args_ptr as i32, args.len() as i32) {
                    Ok(v) => v,
                    Err(_) => return Err(ExecError::Abort("trap_runtime")),
                }
            } else {
                let f = instance
                    .exports
                    .get_function("amadeus_entry")
                    .map_err(|_| ExecError::Abort("no_entry"))?;
                let typed: TypedFunction<(), i32> =
                    f.typed(&store).map_err(|_| ExecError::Abort("type"))?;
                match typed.call(&mut store) {
                    Ok(v) => v,
                    Err(_) => return Err(ExecError::Abort("trap_runtime")),
                }
            };
            if rc < 0 {
                return Err(ExecError::Abort("contract_err"));
            }

            let rem = match get_remaining_points(&mut store, &instance) {
                MeteringPoints::Remaining(n) => n,
                MeteringPoints::Exhausted => 0,
            };
            let consumed = limit.saturating_sub(rem);
            let out = ExecOutput {
                ret: env.as_ref(&store).scratch.clone(),
                logs: Vec::new(),
                gas_used: consumed,
            };
            Ok(out)
        }
        // Fallback when Wasmer is disabled
        #[cfg(not(feature = "with-wasmer-metering"))]
        {
            let _ = (code, func, args, host, fuel_limit);
            return Err(ExecError::Unimplemented);
        }
    }
}

impl<H: Host> Default for Executor<H> {
    fn default() -> Self {
        Self::new()
    }
}

/// Gas accounting helpers and an initial schedule.
pub mod gas {
    #[derive(Debug, Clone, Copy, Default)]
    pub struct Meter {
        pub used: u64,
        pub limit: u64,
    }
    impl Meter {
        pub fn new(limit: u64) -> Self {
            Self { used: 0, limit }
        }
        pub fn charge(&mut self, a: u64) -> Result<(), super::GasError> {
            self.used = self.used.saturating_add(a);
            if self.used > self.limit {
                return Err(super::GasError::Exhausted);
            }
            Ok(())
        }
    }

    #[derive(Debug, Clone, Copy)]
    pub struct Schedule;
    impl Schedule {
        pub const KV_GET_BASE: u64 = 500;
        pub const KV_PUT_BASE: u64 = 500;
        pub const KV_DEL_BASE: u64 = 500;
        pub const KEY_PER_BYTE: u64 = 5;
        pub const VAL_PER_BYTE: u64 = 5;
        pub const SCAN_BASE: u64 = 1000;
        pub const SCAN_PER_PAIR: u64 = 100;
        pub const SCAN_PER_BYTE: u64 = 4;
        pub const CALL_BUILTIN_BASE: u64 = 3_000;
        pub const CALL_CONTRACT_BASE: u64 = 10_000;
        pub const EMIT_LOG_BASE: u64 = 100;
        pub const EMIT_LOG_PER_BYTE: u64 = 2;
    }
}

/// ABI function names expected to be exported by the host and imported by contracts.
pub mod abi_spec {
    pub const MOD: &str = "env";
    pub const KV_GET: &str = "kv_get"; // (ptr,len) -> i32
    pub const KV_PUT: &str = "kv_put"; // (k_ptr,k_len,v_ptr,v_len) -> i32
    pub const KV_DEL: &str = "kv_del"; // (ptr,len) -> i32
    pub const SCAN_PREFIX: &str = "scan_prefix"; // (ptr,len,limit) -> i32
    pub const CALL_BUILTIN: &str = "call_builtin"; // (op,in_ptr,in_len) -> i32
    pub const CALL_CONTRACT: &str = "call_contract"; // (pk_ptr,f_ptr,f_len,a_ptr,a_len) -> i32
    pub const READ_BUF: &str = "read_buf"; // (out_ptr,max_len) -> u32
    pub const SCRATCH_LEN: &str = "scratch_len"; // () -> u32
    pub const RET_SET: &str = "ret_set"; // (ptr,len) -> i32
    pub const GAS: &str = "gas"; // (amount: i64) -> i32
    pub const LOG: &str = "log"; // (ptr,len)
    pub const CALLER_PK: &str = "caller_pk"; // (out_ptr) -> i32
    pub const SELF_PK: &str = "self_pk"; // (out_ptr) -> i32
    pub const ATTACHED_FUNDS: &str = "attached_funds"; // (sym_ptr,sym_cap,amt_ptr,amt_cap) -> i32
}
