//! The code of a design as machine code, made in memory by Cranelift.

use std::mem::transmute;

use astli_ir::Binary;
use cranelift::codegen::ir::FuncRef;
use cranelift::prelude::types::I64;
use cranelift::prelude::*;
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module, default_libcall_names};
use rustc_hash::FxHashMap;

use crate::code::{self, Target, Task};
use crate::machine::{Compiled, Function};
use crate::plan::Plan;
use crate::wide::HELPERS;

struct Code(Option<JITModule>);

impl Drop for Code {
    fn drop(&mut self) {
        let module = self.0.take().expect("only this takes it");
        // SAFETY: only the machine that holds this has the functions, and it
        // runs none any more.
        unsafe { module.free_memory() };
    }
}

pub fn compile(tasks: &[(&Plan, Task)]) -> Compiled {
    let mut flags = settings::builder();
    let check = if cfg!(debug_assertions) {
        "true"
    } else {
        "false"
    };
    // The graph is folded already, so that optimizing only takes time.
    for (name, value) in [("opt_level", "none"), ("enable_verifier", check)] {
        flags.set(name, value).expect("a setting of Cranelift");
    }
    let isa = cranelift_native::builder()
        .expect("a machine Cranelift knows")
        .finish(settings::Flags::new(flags))
        .expect("settings that fit it");
    let mut builder = JITBuilder::with_isa(isa, default_libcall_names());
    for &(name, address, ..) in HELPERS {
        builder.symbol(name, address);
    }
    let mut module = JITModule::new(builder);
    let mut helpers = FxHashMap::default();
    for &(name, _, operands, gives) in HELPERS {
        let mut signature = module.make_signature();
        signature.params = vec![AbiParam::new(I64); operands];
        signature.returns = vec![AbiParam::new(I64); gives.into()];
        let id = module.declare_function(name, Linkage::Import, &signature);
        helpers.insert(name, id.expect("each is declared once"));
    }
    let mut context = module.make_context();
    let mut builder = FunctionBuilderContext::new();
    let made: Vec<FuncId> = (tasks.iter())
        .map(|(plan, task)| {
            let signature = &mut context.func.signature;
            signature.params.push(AbiParam::new(I64));
            signature.returns.push(AbiParam::new(I64));
            let builder = FunctionBuilder::new(&mut context.func, &mut builder);
            let mut body = Body::new(builder, &mut module, &helpers);
            let changed = code::write(plan, task, &mut body);
            body.finish(changed);
            let id = module.declare_anonymous_function(&context.func.signature);
            let id = id.expect("one more function");
            (module.define_function(id, &mut context)).expect("code Cranelift compiles");
            module.clear_context(&mut context);
            id
        })
        .collect();
    module.finalize_definitions().expect("memory for the code");
    let made = made.into_iter().map(|id| {
        let code = module.get_finalized_function(id);
        // SAFETY: every function was declared with this signature.
        unsafe { transmute::<*const u8, Function>(code) }
    });
    (made.collect(), Box::new(Code(Some(module))))
}

struct Body<'f> {
    builder: FunctionBuilder<'f>,
    module: &'f mut JITModule,
    helpers: &'f FxHashMap<&'static str, FuncId>,
    called: FxHashMap<&'static str, FuncRef>,
    memory: Value,
    /// Where each condition that is open goes on: where it does not hold, or
    /// after both if that is written already.
    next: Vec<Block>,
}

impl<'f> Body<'f> {
    fn new(
        mut builder: FunctionBuilder<'f>,
        module: &'f mut JITModule,
        helpers: &'f FxHashMap<&'static str, FuncId>,
    ) -> Body<'f> {
        let entry = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        builder.switch_to_block(entry);
        let memory = builder.block_params(entry)[0];
        Body {
            builder,
            module,
            helpers,
            called: FxHashMap::default(),
            memory,
            next: Vec::new(),
        }
    }

    fn finish(mut self, changed: Value) {
        self.builder.ins().return_(&[changed]);
        self.builder.seal_all_blocks();
        self.builder.finalize(self.module.target_config());
    }
}

impl Target for Body<'_> {
    type Word = Value;
    type Cell = Variable;

    fn word(&mut self, value: u64) -> Value {
        self.builder.ins().iconst(I64, value as i64)
    }

    fn address(&mut self, at: i32) -> Value {
        self.builder.ins().iadd_imm_s(self.memory, i64::from(at))
    }

    fn load(&mut self, from: Option<Value>, at: i32) -> Value {
        let from = from.unwrap_or(self.memory);
        (self.builder.ins()).load(I64, MemFlagsData::trusted(), from, at)
    }

    fn store(&mut self, to: Option<Value>, at: i32, value: Value) {
        let to = to.unwrap_or(self.memory);
        (self.builder.ins()).store(MemFlagsData::trusted(), value, to, at);
    }

    fn op(&mut self, op: Binary, a: Value, b: Value) -> Value {
        let ins = self.builder.ins();
        let holds = match op {
            Binary::And => return ins.band(a, b),
            Binary::Or => return ins.bor(a, b),
            Binary::Xor => return ins.bxor(a, b),
            Binary::Add => return ins.iadd(a, b),
            Binary::Sub => return ins.isub(a, b),
            Binary::Mul => return ins.imul(a, b),
            Binary::DivU => return ins.udiv(a, b),
            Binary::DivS => return ins.sdiv(a, b),
            Binary::RemU => return ins.urem(a, b),
            Binary::RemS => return ins.srem(a, b),
            Binary::Shl => return ins.ishl(a, b),
            Binary::ShrU => return ins.ushr(a, b),
            Binary::ShrS => return ins.sshr(a, b),
            Binary::Eq => IntCC::Equal,
            Binary::Ne => IntCC::NotEqual,
            Binary::LtU => IntCC::UnsignedLessThan,
            Binary::LtS => IntCC::SignedLessThan,
            Binary::LeU => IntCC::UnsignedLessThanOrEqual,
            Binary::LeS => IntCC::SignedLessThanOrEqual,
        };
        let bit = ins.icmp(holds, a, b);
        self.builder.ins().uextend(I64, bit)
    }

    fn ones(&mut self, of: Value) -> Value {
        self.builder.ins().popcnt(of)
    }

    fn select(&mut self, when: Value, then: Value, other: Value) -> Value {
        self.builder.ins().select(when, then, other)
    }

    fn call(&mut self, name: &'static str, operands: &[Value]) -> Option<Value> {
        let function = *self.called.entry(name).or_insert_with(|| {
            let id = self.helpers[name];
            self.module.declare_func_in_func(id, self.builder.func)
        });
        let call = self.builder.ins().call(function, operands);
        self.builder.inst_results(call).first().copied()
    }

    fn begin_if(&mut self, when: Value) {
        let block = self.builder.create_block();
        let next = self.builder.create_block();
        self.builder.ins().brif(when, block, &[], next, &[]);
        self.builder.switch_to_block(block);
        self.next.push(next);
    }

    fn otherwise(&mut self) {
        let after = self.builder.create_block();
        let next = self.next.pop().expect("it began");
        self.builder.ins().jump(after, &[]);
        self.builder.switch_to_block(next);
        self.next.push(after);
    }

    fn end_if(&mut self) {
        let next = self.next.pop().expect("it began");
        self.builder.ins().jump(next, &[]);
        self.builder.switch_to_block(next);
    }

    fn cell(&mut self) -> Variable {
        self.builder.declare_var(I64)
    }

    fn put(&mut self, cell: Variable, value: Value) {
        self.builder.def_var(cell, value);
    }

    fn held(&mut self, cell: Variable) -> Value {
        self.builder.use_var(cell)
    }
}
