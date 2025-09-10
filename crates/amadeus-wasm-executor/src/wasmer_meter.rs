#![cfg(feature = "with-wasmer-metering")]
use std::sync::Arc;
use wasmer::wasmparser::Operator;
use wasmer::{Module, Store, Instance};
use wasmer_compiler_cranelift::Cranelift;
use wasmer_middlewares::metering::{Metering, MeteringPoints};
use wasmer::sys::{CompilerConfig, EngineBuilder};

use crate::{Host, ExecError, ExecOutput};

pub struct ExecutorWasmer<H: Host> {
    _marker: std::marker::PhantomData<H>,
}

impl<H: Host> ExecutorWasmer<H> {
    pub fn new() -> Self { Self { _marker: std::marker::PhantomData } }

    pub fn execute(&self, code: &[u8], _func: &str, _args: &[u8], _host: &mut H) -> Result<ExecOutput, ExecError> {
        // Cost function: simple 1-per-op baseline; refine as needed
        let cost_fn = |op: &Operator| -> u64 {
            match op {
                Operator::MemoryGrow { .. } => 10_000,
                _ => 1,
            }
        };
        let metering = Arc::new(Metering::new(10_000_000u64, cost_fn));
        let mut cfg = Cranelift::default();
        cfg.push_middleware(metering);
        let store = Store::new(EngineBuilder::new(cfg));
        let _module = Module::new(&store, code).map_err(|_| ExecError::Abort("compile"))?;

        // TODO: Wire imports for host funcs and instantiate. For now, just compile check.
        Err(ExecError::Unimplemented)
    }
}

