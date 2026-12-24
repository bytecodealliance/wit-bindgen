//! Post-processor that turns a stock TeaVM `wasm-gc` core Wasm module into a
//! standalone core Wasm module suitable for the WebAssembly Component Model.
//!
//! Unmodified upstream TeaVM (`org.teavm:teavm-core`) emits a `wasm-gc` core
//! module expecting a browser/JS host that provides:
//! - `env.memory` (linear memory used by `org.teavm.runtime.heap.Heap`)
//! - `teavmMemory.{heapOffset, maxSize, notifyHeapResized}`
//! - `teavm.{takeStackTrace, decorateException, ...}`
//! - `teavmDate.{currentTimeMillis, ...}`
//! - `teavmMath.{sin, cos, ...}`
//! - `teavmJso.*` and `wasm:js-string.*` (from `JSOPlugin` / `main(String[])`)
//! - JS-facing exports (`teavm.*`, `teavm_*`, `main` global, exception tag)
//!
//! [`standalone_teavm_wasm`] rewrites those TeaVM-internal imports into
//! internal definitions (leaving all WIT host imports untouched), exports the
//! linear memory as `"memory"`, and strips TeaVM's JS-only exports so that
//! `wit-component` can wrap the module into a valid WebAssembly Component that
//! runs directly in standalone runtimes like Wasmtime with zero JavaScript.

use anyhow::{Context, Result, anyhow};
use std::convert::Infallible;
use wasm_encoder::reencode::{self, Reencode};
use wasm_encoder::{
    AbstractHeapType, CodeSection, ConstExpr, ExportKind, ExportSection, Function, FunctionSection,
    GlobalSection, GlobalType, HeapType, ImportSection, Instruction, MemorySection, Module,
    SectionId, ValType,
};
use wasmparser::{CompositeInnerType, ExternalKind, Parser, Payload, TypeRef};

/// Default byte offset for the start of TeaVM's linear-memory heap (8-byte aligned).
const DEFAULT_HEAP_OFFSET: i32 = 8;

/// Default maximum linear-memory heap size in bytes (128 MiB).
const DEFAULT_MAX_HEAP_SIZE: i32 = 128 * 1024 * 1024;

/// Returns `true` if `module` is one of TeaVM's built-in JS-runtime import modules
/// that should be internalized rather than treated as a WIT host import.
fn is_teavm_runtime_module(module: &str) -> bool {
    matches!(
        module,
        "teavm"
            | "teavmMemory"
            | "teavmDate"
            | "teavmMath"
            | "teavmJso"
            | "teavmConsole"
            | "wasm:js-string"
    )
}

/// Returns `true` if an export should be stripped because it is a TeaVM
/// JS-runtime export rather than a Component Model Canonical ABI export.
fn should_strip_export(name: &str, kind: ExternalKind) -> bool {
    if name.starts_with("teavm.") || name.starts_with("teavm_") {
        return true;
    }
    // Component Model Canonical ABI exports are functions and linear memory.
    // TeaVM exports `main` as a global (externref) and `teavm.javaException` as a tag.
    matches!(kind, ExternalKind::Global | ExternalKind::Tag)
}

#[derive(Clone)]
struct ReplacedFunc {
    module: String,
    name: String,
    type_idx: u32,
}

#[derive(Clone)]
struct ReplacedGlobal {
    name: String,
    ty: wasmparser::GlobalType,
}

struct ModuleAnalysis {
    types: Vec<wasmparser::SubType>,
    func_map: Vec<u32>,
    global_map: Vec<u32>,
    mem_map: Vec<u32>,
    replaced_funcs: Vec<ReplacedFunc>,
    replaced_globals: Vec<ReplacedGlobal>,
    replaced_memory: Option<wasmparser::MemoryType>,
    max_heap_size: i32,
}

fn analyze(wasm: &[u8]) -> Result<ModuleAnalysis> {
    let mut types = Vec::new();
    let mut kept_func_imports = Vec::new();
    let mut replaced_func_imports: Vec<(u32, ReplacedFunc)> = Vec::new();
    let mut kept_global_imports = Vec::new();
    let mut replaced_global_imports: Vec<(u32, ReplacedGlobal)> = Vec::new();
    let mut kept_mem_imports = Vec::new();
    let mut replaced_memory: Option<(u32, wasmparser::MemoryType)> = None;

    let mut num_imp_funcs = 0u32;
    let mut num_imp_globals = 0u32;
    let mut num_imp_mems = 0u32;
    let mut num_def_funcs = 0u32;
    let mut num_def_globals = 0u32;
    let mut num_def_mems = 0u32;

    for payload in Parser::new(0).parse_all(wasm) {
        match payload.context("failed to parse TeaVM wasm module")? {
            Payload::TypeSection(reader) => {
                for group in reader {
                    let group = group?;
                    for sub_ty in group.into_types() {
                        types.push(sub_ty);
                    }
                }
            }
            Payload::ImportSection(reader) => {
                for import in reader.into_imports() {
                    let import = import?;
                    match import.ty {
                        TypeRef::Func(type_idx) | TypeRef::FuncExact(type_idx) => {
                            let idx = num_imp_funcs;
                            num_imp_funcs += 1;
                            if is_teavm_runtime_module(import.module) {
                                replaced_func_imports.push((
                                    idx,
                                    ReplacedFunc {
                                        module: import.module.to_string(),
                                        name: import.name.to_string(),
                                        type_idx,
                                    },
                                ));
                            } else {
                                kept_func_imports.push(idx);
                            }
                        }
                        TypeRef::Global(glob_ty) => {
                            let idx = num_imp_globals;
                            num_imp_globals += 1;
                            if import.module == "teavmMemory"
                                && matches!(import.name, "heapOffset" | "maxSize")
                            {
                                replaced_global_imports.push((
                                    idx,
                                    ReplacedGlobal {
                                        name: import.name.to_string(),
                                        ty: glob_ty,
                                    },
                                ));
                            } else {
                                kept_global_imports.push(idx);
                            }
                        }
                        TypeRef::Memory(mem_ty) => {
                            let idx = num_imp_mems;
                            num_imp_mems += 1;
                            if import.module == "env" && import.name == "memory" {
                                replaced_memory = Some((idx, mem_ty));
                            } else {
                                kept_mem_imports.push(idx);
                            }
                        }
                        TypeRef::Table(_) | TypeRef::Tag(_) => {}
                    }
                }
            }
            Payload::FunctionSection(reader) => {
                num_def_funcs = reader.count();
            }
            Payload::GlobalSection(reader) => {
                num_def_globals = reader.count();
            }
            Payload::MemorySection(reader) => {
                num_def_mems = reader.count();
            }
            _ => {}
        }
    }

    // Build function index map:
    //   kept imports:      0 .. kept_func_imports.len()
    //   replaced imports:  kept .. kept + replaced_func_imports.len()
    //   defined functions: kept + replaced ..
    let total_funcs = (num_imp_funcs + num_def_funcs) as usize;
    let mut func_map = vec![0u32; total_funcs];
    let mut next_func = 0u32;
    for old_idx in &kept_func_imports {
        func_map[*old_idx as usize] = next_func;
        next_func += 1;
    }
    for (old_idx, _) in &replaced_func_imports {
        func_map[*old_idx as usize] = next_func;
        next_func += 1;
    }
    for i in 0..num_def_funcs {
        func_map[(num_imp_funcs + i) as usize] = next_func;
        next_func += 1;
    }

    // Build global index map:
    let total_globals = (num_imp_globals + num_def_globals) as usize;
    let mut global_map = vec![0u32; total_globals];
    let mut next_global = 0u32;
    for old_idx in &kept_global_imports {
        global_map[*old_idx as usize] = next_global;
        next_global += 1;
    }
    for (old_idx, _) in &replaced_global_imports {
        global_map[*old_idx as usize] = next_global;
        next_global += 1;
    }
    for i in 0..num_def_globals {
        global_map[(num_imp_globals + i) as usize] = next_global;
        next_global += 1;
    }

    // Build memory index map:
    let total_mems = (num_imp_mems + num_def_mems) as usize;
    let mut mem_map = vec![0u32; total_mems];
    let mut next_mem = 0u32;
    for old_idx in &kept_mem_imports {
        mem_map[*old_idx as usize] = next_mem;
        next_mem += 1;
    }
    if let Some((old_idx, _)) = replaced_memory {
        mem_map[old_idx as usize] = next_mem;
        next_mem += 1;
    }
    for i in 0..num_def_mems {
        mem_map[(num_imp_mems + i) as usize] = next_mem;
        next_mem += 1;
    }

    let max_heap_size = if let Some((_, mem_ty)) = replaced_memory {
        let max_bytes = mem_ty
            .maximum
            .map(|pages| pages.saturating_mul(65536))
            .unwrap_or(DEFAULT_MAX_HEAP_SIZE as u64);
        max_bytes.min(DEFAULT_MAX_HEAP_SIZE as u64) as i32
    } else {
        DEFAULT_MAX_HEAP_SIZE
    };

    Ok(ModuleAnalysis {
        types,
        func_map,
        global_map,
        mem_map,
        replaced_funcs: replaced_func_imports.into_iter().map(|(_, f)| f).collect(),
        replaced_globals: replaced_global_imports
            .into_iter()
            .map(|(_, g)| g)
            .collect(),
        replaced_memory: replaced_memory.map(|(_, m)| m),
        max_heap_size,
    })
}

struct TeaVmReencoder {
    analysis: ModuleAnalysis,
    emitted_functions: bool,
    emitted_memory: bool,
    emitted_globals: bool,
    emitted_exports: bool,
    emitted_code: bool,
}

impl TeaVmReencoder {
    fn synthesize_func_body(
        &mut self,
        rf: &ReplacedFunc,
    ) -> Result<Function, reencode::Error<Infallible>> {
        let sub_ty = &self.analysis.types[rf.type_idx as usize];
        let func_ty = match &sub_ty.composite_type.inner {
            CompositeInnerType::Func(ft) => ft.clone(),
            _ => unreachable!("imported function type must be a func type"),
        };

        // Provide pure-Wasm implementations for `teavmMath` functions.
        if rf.module == "teavmMath" {
            if let Some(f) = synthesize_teavm_math(&rf.name, &func_ty) {
                return Ok(f);
            }
        }

        // Default stub body returning safe zero/null/dummy values matching the signature.
        let mut f = Function::new([]);
        for result_ty in func_ty.results() {
            let encoded_ty = self.val_type(*result_ty)?;
            match encoded_ty {
                ValType::I32 => {
                    f.instruction(&Instruction::I32Const(0));
                }
                ValType::I64 => {
                    f.instruction(&Instruction::I64Const(0));
                }
                ValType::F32 => {
                    f.instruction(&Instruction::F32Const(0.0.into()));
                }
                ValType::F64 => {
                    f.instruction(&Instruction::F64Const(0.0.into()));
                }
                ValType::V128 => {
                    f.instruction(&Instruction::V128Const(0));
                }
                ValType::Ref(rt) => {
                    if rt.nullable {
                        f.instruction(&Instruction::RefNull(rt.heap_type));
                    } else {
                        match rt.heap_type {
                            HeapType::Abstract {
                                shared: false,
                                ty: AbstractHeapType::Extern,
                            } => {
                                // Construct a valid non-null `(ref extern)` without any host import.
                                f.instruction(&Instruction::I32Const(0));
                                f.instruction(&Instruction::RefI31);
                                f.instruction(&Instruction::ExternConvertAny);
                            }
                            HeapType::Abstract {
                                shared: false,
                                ty:
                                    AbstractHeapType::Any | AbstractHeapType::Eq | AbstractHeapType::I31,
                            } => {
                                f.instruction(&Instruction::I32Const(0));
                                f.instruction(&Instruction::RefI31);
                            }
                            _ => {
                                f.instruction(&Instruction::Unreachable);
                            }
                        }
                    }
                }
            }
        }
        f.instruction(&Instruction::End);
        Ok(f)
    }

    fn emit_replaced_globals(
        &mut self,
        globals: &mut GlobalSection,
    ) -> Result<(), reencode::Error<Infallible>> {
        let replaced = self.analysis.replaced_globals.clone();
        for g in replaced {
            let val = match g.name.as_str() {
                "heapOffset" => DEFAULT_HEAP_OFFSET,
                "maxSize" => self.analysis.max_heap_size,
                _ => 0,
            };
            let ty = GlobalType {
                val_type: self.val_type(g.ty.content_type)?,
                mutable: g.ty.mutable,
                shared: g.ty.shared,
            };
            globals.global(ty, &ConstExpr::i32_const(val));
        }
        Ok(())
    }

    fn emit_replaced_memory(
        &mut self,
        memories: &mut MemorySection,
    ) -> Result<(), reencode::Error<Infallible>> {
        if let Some(mem_ty) = self.analysis.replaced_memory {
            memories.memory(self.memory_type(mem_ty)?);
        }
        Ok(())
    }
}

impl Reencode for TeaVmReencoder {
    type Error = Infallible;

    fn function_index(&mut self, func: u32) -> Result<u32, reencode::Error<Self::Error>> {
        Ok(self.analysis.func_map[func as usize])
    }

    fn global_index(&mut self, global: u32) -> Result<u32, reencode::Error<Self::Error>> {
        Ok(self.analysis.global_map[global as usize])
    }

    fn memory_index(&mut self, memory: u32) -> Result<u32, reencode::Error<Self::Error>> {
        Ok(self.analysis.mem_map[memory as usize])
    }

    fn parse_import_section(
        &mut self,
        imports: &mut ImportSection,
        section: wasmparser::ImportSectionReader<'_>,
    ) -> Result<(), reencode::Error<Self::Error>> {
        for import in section.into_imports() {
            let import = import?;
            self.parse_import(imports, import)?;
        }
        Ok(())
    }

    fn parse_import(
        &mut self,
        imports: &mut ImportSection,
        import: wasmparser::Import<'_>,
    ) -> Result<(), reencode::Error<Self::Error>> {
        match import.ty {
            TypeRef::Func(_) | TypeRef::FuncExact(_) if is_teavm_runtime_module(import.module) => {
                Ok(())
            }
            TypeRef::Global(_)
                if import.module == "teavmMemory"
                    && matches!(import.name, "heapOffset" | "maxSize") =>
            {
                Ok(())
            }
            TypeRef::Memory(_) if import.module == "env" && import.name == "memory" => Ok(()),
            _ => reencode::utils::parse_import(self, imports, import),
        }
    }

    fn parse_function_section(
        &mut self,
        functions: &mut FunctionSection,
        section: wasmparser::FunctionSectionReader<'_>,
    ) -> Result<(), reencode::Error<Self::Error>> {
        self.emitted_functions = true;
        for rf in &self.analysis.replaced_funcs {
            functions.function(rf.type_idx);
        }
        reencode::utils::parse_function_section(self, functions, section)
    }

    fn parse_memory_section(
        &mut self,
        memories: &mut MemorySection,
        section: wasmparser::MemorySectionReader<'_>,
    ) -> Result<(), reencode::Error<Self::Error>> {
        self.emitted_memory = true;
        self.emit_replaced_memory(memories)?;
        reencode::utils::parse_memory_section(self, memories, section)
    }

    fn parse_global_section(
        &mut self,
        globals: &mut GlobalSection,
        section: wasmparser::GlobalSectionReader<'_>,
    ) -> Result<(), reencode::Error<Self::Error>> {
        self.emitted_globals = true;
        self.emit_replaced_globals(globals)?;
        reencode::utils::parse_global_section(self, globals, section)
    }

    fn parse_export_section(
        &mut self,
        exports: &mut ExportSection,
        section: wasmparser::ExportSectionReader<'_>,
    ) -> Result<(), reencode::Error<Self::Error>> {
        self.emitted_exports = true;
        let mut has_memory_export = false;
        for export in section {
            let export = export?;
            if should_strip_export(export.name, export.kind) {
                continue;
            }
            if export.name == "memory" && export.kind == ExternalKind::Memory {
                has_memory_export = true;
            }
            reencode::utils::parse_export(self, exports, export)?;
        }
        if !has_memory_export && self.analysis.replaced_memory.is_some() {
            exports.export("memory", ExportKind::Memory, 0);
        }
        Ok(())
    }

    fn parse_code_section(
        &mut self,
        code: &mut CodeSection,
        section: wasmparser::CodeSectionReader<'_>,
    ) -> Result<(), reencode::Error<Self::Error>> {
        self.emitted_code = true;
        let replaced = self.analysis.replaced_funcs.clone();
        for rf in &replaced {
            let func = self.synthesize_func_body(rf)?;
            code.function(&func);
        }
        reencode::utils::parse_code_section(self, code, section)
    }

    fn parse_custom_section(
        &mut self,
        module: &mut Module,
        section: wasmparser::CustomSectionReader<'_>,
    ) -> Result<(), reencode::Error<Self::Error>> {
        // Drop the `name` section since function/global indices were remapped
        // and TeaVM can emit unsorted name indices.
        if section.name() == "name" {
            return Ok(());
        }
        reencode::utils::parse_custom_section(self, module, section)
    }

    fn intersperse_section_hook(
        &mut self,
        module: &mut Module,
        _after: Option<SectionId>,
        before: Option<SectionId>,
    ) -> Result<(), reencode::Error<Self::Error>> {
        let is_after_func = matches!(
            before,
            Some(
                SectionId::Table
                    | SectionId::Memory
                    | SectionId::Tag
                    | SectionId::Global
                    | SectionId::Export
                    | SectionId::Start
                    | SectionId::Element
                    | SectionId::DataCount
                    | SectionId::Code
                    | SectionId::Data
            ) | None
        );
        if is_after_func && !self.emitted_functions && !self.analysis.replaced_funcs.is_empty() {
            self.emitted_functions = true;
            let mut functions = FunctionSection::new();
            for rf in &self.analysis.replaced_funcs {
                functions.function(rf.type_idx);
            }
            module.section(&functions);
        }

        let is_after_mem = matches!(
            before,
            Some(
                SectionId::Tag
                    | SectionId::Global
                    | SectionId::Export
                    | SectionId::Start
                    | SectionId::Element
                    | SectionId::DataCount
                    | SectionId::Code
                    | SectionId::Data
            ) | None
        );
        if is_after_mem && !self.emitted_memory && self.analysis.replaced_memory.is_some() {
            self.emitted_memory = true;
            let mut memories = MemorySection::new();
            self.emit_replaced_memory(&mut memories)?;
            module.section(&memories);
        }

        let is_after_global = matches!(
            before,
            Some(
                SectionId::Export
                    | SectionId::Start
                    | SectionId::Element
                    | SectionId::DataCount
                    | SectionId::Code
                    | SectionId::Data
            ) | None
        );
        if is_after_global && !self.emitted_globals && !self.analysis.replaced_globals.is_empty() {
            self.emitted_globals = true;
            let mut globals = GlobalSection::new();
            self.emit_replaced_globals(&mut globals)?;
            module.section(&globals);
        }

        let is_after_export = matches!(
            before,
            Some(
                SectionId::Start
                    | SectionId::Element
                    | SectionId::DataCount
                    | SectionId::Code
                    | SectionId::Data
            ) | None
        );
        if is_after_export && !self.emitted_exports && self.analysis.replaced_memory.is_some() {
            self.emitted_exports = true;
            let mut exports = ExportSection::new();
            exports.export("memory", ExportKind::Memory, 0);
            module.section(&exports);
        }

        let is_after_code = matches!(before, Some(SectionId::Data) | None);
        if is_after_code && !self.emitted_code && !self.analysis.replaced_funcs.is_empty() {
            self.emitted_code = true;
            let mut code = CodeSection::new();
            let replaced = self.analysis.replaced_funcs.clone();
            for rf in &replaced {
                let func = self.synthesize_func_body(rf)?;
                code.function(&func);
            }
            module.section(&code);
        }

        Ok(())
    }
}

/// Synthesize pure-Wasm implementations for common `teavmMath` imports so
/// `java.lang.Math` works inside standalone Wasm runtimes without JS.
fn synthesize_teavm_math(name: &str, func_ty: &wasmparser::FuncType) -> Option<Function> {
    use wasmparser::ValType as PVal;
    match (name, func_ty.params(), func_ty.results()) {
        ("hypot", [PVal::F64, PVal::F64], [PVal::F64]) => {
            let mut f = Function::new([]);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::F64Mul);
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::F64Mul);
            f.instruction(&Instruction::F64Add);
            f.instruction(&Instruction::F64Sqrt);
            f.instruction(&Instruction::End);
            Some(f)
        }
        ("sin", [PVal::F64], [PVal::F64]) => Some(emit_sin_cos(false)),
        ("cos", [PVal::F64], [PVal::F64]) => Some(emit_sin_cos(true)),
        ("exp", [PVal::F64], [PVal::F64]) => Some(emit_exp()),
        _ => None,
    }
}

/// Range-reduced Taylor polynomial for `sin(x)` or `cos(x)` in pure Wasm `f64`.
fn emit_sin_cos(is_cos: bool) -> Function {
    // locals: 0 = x (param), 1 = y, 2 = y2, 3 = term, 4 = sum, 5 = k (f64)
    let mut f = Function::new([(5, ValType::F64)]);
    // y = x (+ pi/2 if cos)
    f.instruction(&Instruction::LocalGet(0));
    if is_cos {
        f.instruction(&Instruction::F64Const(std::f64::consts::FRAC_PI_2.into()));
        f.instruction(&Instruction::F64Add);
    }
    // Range reduce y to [-pi, pi]: y = y - 2*pi * nearest(y / (2*pi))
    f.instruction(&Instruction::LocalTee(1));
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::F64Const((1.0 / std::f64::consts::TAU).into()));
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::F64Nearest);
    f.instruction(&Instruction::F64Const(std::f64::consts::TAU.into()));
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::F64Sub);
    f.instruction(&Instruction::LocalTee(1));
    // y2 = y * y
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::LocalSet(2));
    // sum = y, term = y, k = 1.0
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::LocalTee(3));
    f.instruction(&Instruction::LocalSet(4));
    f.instruction(&Instruction::F64Const(1.0.into()));
    f.instruction(&Instruction::LocalSet(5));
    // 10 Taylor terms (covers [-pi, pi] to full IEEE-754 f64 precision)
    f.instruction(&Instruction::Loop(wasm_encoder::BlockType::Empty));
    // term = -term * y2 / ((2k) * (2k + 1))
    f.instruction(&Instruction::LocalGet(3));
    f.instruction(&Instruction::F64Neg);
    f.instruction(&Instruction::LocalGet(2));
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::LocalGet(5));
    f.instruction(&Instruction::F64Const(2.0.into()));
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::F64Div);
    f.instruction(&Instruction::LocalGet(5));
    f.instruction(&Instruction::F64Const(2.0.into()));
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::F64Const(1.0.into()));
    f.instruction(&Instruction::F64Add);
    f.instruction(&Instruction::F64Div);
    f.instruction(&Instruction::LocalTee(3));
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::F64Add);
    f.instruction(&Instruction::LocalSet(4));
    // k += 1; br_if 0 (k <= 12)
    f.instruction(&Instruction::LocalGet(5));
    f.instruction(&Instruction::F64Const(1.0.into()));
    f.instruction(&Instruction::F64Add);
    f.instruction(&Instruction::LocalTee(5));
    f.instruction(&Instruction::F64Const(12.0.into()));
    f.instruction(&Instruction::F64Le);
    f.instruction(&Instruction::BrIf(0));
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::End);
    f
}

/// Range-reduced `exp(x)` in pure Wasm `f64` using `exp(x) = 2^n * exp(r)`.
fn emit_exp() -> Function {
    // locals: 0 = x (param), 1 = r, 2 = term, 3 = sum, 4 = k, 5 = n (i64)
    let mut f = Function::new([(4, ValType::F64), (1, ValType::I64)]);
    // n = trunc(nearest(x / ln(2)))
    f.instruction(&Instruction::LocalGet(0));
    f.instruction(&Instruction::F64Const(std::f64::consts::LOG2_E.into()));
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::F64Nearest);
    f.instruction(&Instruction::LocalTee(1)); // n as f64 temporarily
    f.instruction(&Instruction::I64TruncSatF64S);
    f.instruction(&Instruction::LocalSet(5));
    // r = x - n * ln(2)
    f.instruction(&Instruction::LocalGet(0));
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::F64Const(std::f64::consts::LN_2.into()));
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::F64Sub);
    f.instruction(&Instruction::LocalSet(1));
    // sum = 1.0, term = 1.0, k = 1.0
    f.instruction(&Instruction::F64Const(1.0.into()));
    f.instruction(&Instruction::LocalTee(2));
    f.instruction(&Instruction::LocalSet(3));
    f.instruction(&Instruction::F64Const(1.0.into()));
    f.instruction(&Instruction::LocalSet(4));
    // 14 Taylor terms on |r| <= ln(2)/2
    f.instruction(&Instruction::Loop(wasm_encoder::BlockType::Empty));
    f.instruction(&Instruction::LocalGet(2));
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::F64Div);
    f.instruction(&Instruction::LocalTee(2));
    f.instruction(&Instruction::LocalGet(3));
    f.instruction(&Instruction::F64Add);
    f.instruction(&Instruction::LocalSet(3));
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::F64Const(1.0.into()));
    f.instruction(&Instruction::F64Add);
    f.instruction(&Instruction::LocalTee(4));
    f.instruction(&Instruction::F64Const(14.0.into()));
    f.instruction(&Instruction::F64Le);
    f.instruction(&Instruction::BrIf(0));
    f.instruction(&Instruction::End);
    // Scale by 2^n via IEEE-754 exponent bits: ((n + 1023) << 52)
    f.instruction(&Instruction::LocalGet(3));
    f.instruction(&Instruction::LocalGet(5));
    f.instruction(&Instruction::I64Const(1023));
    f.instruction(&Instruction::I64Add);
    f.instruction(&Instruction::I64Const(52));
    f.instruction(&Instruction::I64Shl);
    f.instruction(&Instruction::F64ReinterpretI64);
    f.instruction(&Instruction::F64Mul);
    f.instruction(&Instruction::End);
    f
}

/// Rewrites a stock TeaVM `wasm-gc` core Wasm module so that it exports its
/// own linear memory and has no JS-runtime imports or exports.
///
/// All non-TeaVM imports (e.g. WIT host imports) and WIT guest exports are
/// preserved intact.
pub fn standalone_teavm_wasm(wasm: &[u8]) -> Result<Vec<u8>> {
    let analysis = analyze(wasm)?;
    let mut reencoder = TeaVmReencoder {
        analysis,
        emitted_functions: false,
        emitted_memory: false,
        emitted_globals: false,
        emitted_exports: false,
        emitted_code: false,
    };

    let mut module = Module::new();
    reencoder
        .parse_core_module(&mut module, Parser::new(0), wasm)
        .map_err(|e| anyhow!("failed to rewrite TeaVM wasm module: {e:?}"))?;
    Ok(module.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_encoder::{EntityType, MemoryType, TypeSection};

    #[test]
    fn rewrites_teavm_imports_and_preserves_wit_imports() {
        let mut m = Module::new();

        let mut types = TypeSection::new();
        // type 0: (i32) -> (i32)
        types.ty().function([ValType::I32], [ValType::I32]);
        // type 1: () -> ()
        types.ty().function([], []);
        // type 2: (f64) -> (f64)
        types.ty().function([ValType::F64], [ValType::F64]);
        // type 3: () -> (ref extern)
        types.ty().function(
            [],
            [ValType::Ref(wasm_encoder::RefType {
                nullable: false,
                heap_type: HeapType::Abstract {
                    shared: false,
                    ty: AbstractHeapType::Extern,
                },
            })],
        );
        m.section(&types);

        let mut imports = ImportSection::new();
        imports.import(
            "env",
            "memory",
            MemoryType {
                minimum: 33,
                maximum: Some(2048),
                memory64: false,
                shared: false,
                page_size_log2: None,
            },
        );
        imports.import("teavmMemory", "notifyHeapResized", EntityType::Function(1));
        imports.import("teavmMath", "sin", EntityType::Function(2));
        imports.import("wasm:js-string", "fromCharCode", EntityType::Function(3));
        imports.import("test:pkg/iface", "host-fn", EntityType::Function(0));
        imports.import(
            "teavmMemory",
            "heapOffset",
            GlobalType {
                val_type: ValType::I32,
                mutable: false,
                shared: false,
            },
        );
        imports.import(
            "teavmMemory",
            "maxSize",
            GlobalType {
                val_type: ValType::I32,
                mutable: false,
                shared: false,
            },
        );
        m.section(&imports);

        let mut funcs = FunctionSection::new();
        funcs.function(0); // old func 4: calls host-fn (old 3), sin (old 1), notifyHeapResized (old 0)
        m.section(&funcs);

        let mut exports = ExportSection::new();
        exports.export("guest-fn", ExportKind::Func, 4);
        exports.export("teavm.malloc", ExportKind::Func, 4);
        exports.export("main", ExportKind::Global, 0);
        m.section(&exports);

        let mut code = CodeSection::new();
        let mut f = Function::new([]);
        f.instruction(&Instruction::Call(0)); // notifyHeapResized
        f.instruction(&Instruction::F64Const(1.0.into()));
        f.instruction(&Instruction::Call(1)); // sin
        f.instruction(&Instruction::Drop);
        f.instruction(&Instruction::Call(2)); // fromCharCode -> (ref extern)
        f.instruction(&Instruction::Drop);
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::GlobalGet(0)); // heapOffset
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::Call(3)); // host-fn
        f.instruction(&Instruction::End);
        code.function(&f);
        m.section(&code);

        let input = m.finish();
        wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
            .validate_all(&input)
            .expect("synthetic input must be valid");

        let output = standalone_teavm_wasm(&input).expect("rewrite failed");
        wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
            .validate_all(&output)
            .expect("rewritten output must be valid");

        // Verify only the WIT import remains, and only `guest-fn` + `memory` are exported.
        let mut remaining_imports = Vec::new();
        let mut remaining_exports = Vec::new();
        for payload in Parser::new(0).parse_all(&output) {
            match payload.unwrap() {
                Payload::ImportSection(r) => {
                    for imp in r.into_imports() {
                        let imp = imp.unwrap();
                        remaining_imports.push((imp.module.to_string(), imp.name.to_string()));
                    }
                }
                Payload::ExportSection(r) => {
                    for exp in r {
                        let exp = exp.unwrap();
                        remaining_exports.push(exp.name.to_string());
                    }
                }
                _ => {}
            }
        }
        assert_eq!(
            remaining_imports,
            vec![("test:pkg/iface".to_string(), "host-fn".to_string())]
        );
        assert_eq!(
            remaining_exports,
            vec!["guest-fn".to_string(), "memory".to_string()]
        );
    }

    #[test]
    fn test_standalone_teavm_wasm_from_env() {
        let Ok(path) = std::env::var("TEAVM_TEST_WASM") else {
            return;
        };
        let input = std::fs::read(&path).unwrap();
        let output = standalone_teavm_wasm(&input).unwrap();
        if let Ok(out_path) = std::env::var("TEAVM_TEST_WASM_OUT") {
            std::fs::write(&out_path, &output).unwrap();
        }
        wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all())
            .validate_all(&output)
            .expect("rewritten wasm must be valid");
    }
}
