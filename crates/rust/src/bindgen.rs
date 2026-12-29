use crate::{
    ConstructorReturnType, InterfaceGenerator, RustFlagsRepr, classify_constructor_return_type,
    int_repr, to_rust_ident,
};
use heck::*;
use std::fmt::Write as _;
use std::mem;
use wit_bindgen_core::abi::{AbiVariant, Bindgen, Instruction, LiftLower, WasmType};
use wit_bindgen_core::{
    ChainingMode, Source, dealias, make_external_component, make_external_symbol,
    symbol_extensions, uwrite, uwriteln, wit_parser::*,
};

pub(super) struct FunctionBindgen<'a, 'b> {
    pub r#gen: &'b mut InterfaceGenerator<'a>,
    params: Vec<String>,
    wasm_import_module: &'b str,
    pub src: Source,
    blocks: Vec<String>,
    block_storage: Vec<Source>,
    tmp: usize,
    pub needs_cleanup_list: bool,
    pub import_return_pointer_area_size: ArchitectureSize,
    pub import_return_pointer_area_align: Alignment,
    pub handle_decls: Vec<String>,
    /// Symmetric async exports: the code calling `start_task` was generated
    /// (after lifting the arguments), the caller only has to close it.
    pub task_started: bool,
    /// Inside of the closure which lifts the results of a symmetric async import
    lifting_results: bool,
    always_owned: bool,
    /// The lowered values are handed over to the receiver (the payload of a
    /// symmetric future or stream), they must neither be freed nor borrowed.
    pub(super) handover: bool,
    return_self: Option<ChainingMode>,
}

pub const POINTER_SIZE_EXPRESSION: &str = "::core::mem::size_of::<*const u8>()";

impl<'a, 'b> FunctionBindgen<'a, 'b> {
    pub(super) fn new(
        r#gen: &'b mut InterfaceGenerator<'a>,
        params: Vec<String>,
        wasm_import_module: &'b str,
        always_owned: bool,
        return_self: Option<ChainingMode>,
    ) -> FunctionBindgen<'a, 'b> {
        FunctionBindgen {
            r#gen,
            params,
            wasm_import_module,
            src: Default::default(),
            blocks: Vec::new(),
            block_storage: Vec::new(),
            tmp: 0,
            needs_cleanup_list: false,
            import_return_pointer_area_size: Default::default(),
            import_return_pointer_area_align: Default::default(),
            handle_decls: Vec::new(),
            task_started: false,
            lifting_results: false,
            always_owned,
            handover: false,
            return_self,
        }
    }

    fn cleanup(&mut self, cleanup_value: &str) {
        if self.block_storage.len() > 0 {
            self.needs_cleanup_list = true;
            uwriteln!(self.src, "cleanup_list.extend({cleanup_value});");
        }
    }

    fn declare_import(
        &mut self,
        module_prefix: &str,
        name: &str,
        params: &[WasmType],
        results: &[WasmType],
        func: Option<&Function>,
    ) -> String {
        let rust_name = String::from(module_prefix)
            + &if self.r#gen.r#gen.opts.symmetric
                && func.is_some()
                && self.r#gen.r#gen.opts.hash_in_symbol
            {
                let func = func.unwrap();
                let hash = wit_bindgen_core::symmetric::hash(self.r#gen.resolve, func);
                make_external_component(
                    func.standard32_core_export_name(Some(self.wasm_import_module))
                        .as_ref(),
                ) + &format!("H{hash:016x}")
            } else {
                make_external_symbol(self.wasm_import_module, name, AbiVariant::GuestImport)
                    + func.map_or("", symbol_extensions)
            };
        if let Some(library) = &self.r#gen.r#gen.opts.link_name {
            self.src.push_str(&format!(
                "\n#[cfg_attr(not(target_arch = \"wasm32\"), link(name = \"{library}\"))]"
            ));
        }
        self.src.push_str(&crate::declare_import(
            self.wasm_import_module,
            name,
            &rust_name,
            params,
            results,
            self.r#gen.r#gen.runtime_path(),
            self.r#gen.r#gen.opts.symmetric,
        ));
        rust_name
    }

    fn let_results(&mut self, amt: usize, results: &mut Vec<String>) {
        match amt {
            0 => {}
            1 => {
                let tmp = self.tmp();
                let res = format!("result{tmp}");
                self.push_str("let ");
                self.push_str(&res);
                results.push(res);
                self.push_str(" = ");
            }
            n => {
                let tmp = self.tmp();
                self.push_str("let (");
                for i in 0..n {
                    let arg = format!("result{tmp}_{i}");
                    self.push_str(&arg);
                    self.push_str(",");
                    results.push(arg);
                }
                self.push_str(") = ");
            }
        }
    }

    fn record_lower(
        &mut self,
        id: TypeId,
        record: &Record,
        operand: &str,
        results: &mut Vec<String>,
    ) {
        let tmp = self.tmp();
        self.push_str("let ");
        let name = self.typename_lower(id);
        self.push_str(&name);
        self.push_str("{ ");
        for field in record.fields.iter() {
            let name = to_rust_ident(&field.name);
            let arg = format!("{name}{tmp}");
            self.push_str(&name);
            self.push_str(":");
            self.push_str(&arg);
            self.push_str(", ");
            results.push(arg);
        }
        self.push_str("} = ");
        self.push_str(operand);
        self.push_str(";\n");
    }

    fn record_lift(
        &mut self,
        id: TypeId,
        ty: &Record,
        operands: &[String],
        results: &mut Vec<String>,
    ) {
        let mut result = self.typename_lift(id);
        result.push_str("{\n");
        for (field, val) in ty.fields.iter().zip(operands) {
            result.push_str(&to_rust_ident(&field.name));
            result.push_str(": ");
            result.push_str(val);
            result.push_str(",\n");
        }
        result.push('}');
        results.push(result);
    }

    fn tuple_lower(&mut self, tuple: &Tuple, operand: &str, results: &mut Vec<String>) {
        let tmp = self.tmp();
        self.push_str("let (");
        for i in 0..tuple.types.len() {
            let arg = format!("t{tmp}_{i}");
            self.push_str(&arg);
            self.push_str(", ");
            results.push(arg);
        }
        self.push_str(") = ");
        self.push_str(operand);
        self.push_str(";\n");
    }

    fn tuple_lift(&mut self, operands: &[String], results: &mut Vec<String>) {
        if operands.len() == 1 {
            results.push(format!("({},)", operands[0]));
        } else {
            results.push(format!("({})", operands.join(", ")));
        }
    }

    fn map_entry_layout(&self, key: &Type, value: &Type) -> ElementInfo {
        self.r#gen.sizes.record([key, value])
    }

    fn typename_lower(&self, id: TypeId) -> String {
        let owned = self.always_owned
            || match self.lift_lower() {
                LiftLower::LowerArgsLiftResults => false,
                LiftLower::LiftArgsLowerResults => true,
                LiftLower::Symmetric => todo!(),
            };
        self.r#gen.type_path(id, owned)
    }

    fn typename_lift(&self, id: TypeId) -> String {
        self.r#gen.type_path(id, true)
    }

    fn push_str(&mut self, s: &str) {
        self.src.push_str(s);
    }

    fn tmp(&mut self) -> usize {
        let ret = self.tmp;
        self.tmp += 1;
        ret
    }

    fn lift_lower(&self) -> LiftLower {
        if self.r#gen.in_import {
            LiftLower::LowerArgsLiftResults
        } else {
            LiftLower::LiftArgsLowerResults
        }
    }
}

impl Bindgen for FunctionBindgen<'_, '_> {
    type Operand = String;

    fn push_block(&mut self) {
        let prev_src = mem::take(&mut self.src);
        self.block_storage.push(prev_src);
    }

    fn finish_block(&mut self, operands: &mut Vec<String>) {
        let prev_src = self.block_storage.pop().unwrap();
        let src = mem::replace(&mut self.src, prev_src);
        let expr = match operands.len() {
            0 => "()".to_string(),
            1 => operands[0].clone(),
            _ => format!("({})", operands.join(", ")),
        };
        if src.is_empty() {
            self.blocks.push(expr);
        } else if operands.is_empty() {
            self.blocks.push(format!("{{\n{}}}", &src[..]));
        } else {
            self.blocks.push(format!("{{\n{}\n{}\n}}", &src[..], expr));
        }
    }

    fn return_pointer(&mut self, size: ArchitectureSize, align: Alignment) -> String {
        let tmp = self.tmp();

        // Imports get a per-function return area to facilitate using the
        // stack whereas exports use a per-module return area to cut down on
        // stack usage. Note that for imports this also facilitates "adapter
        // modules" for components to not have data segments.
        if size.is_empty() {
            // If the size requested is 0 then we know it won't be written to so
            // hand out a null pointer. This can happen with async for example
            // when the params or results are zero-sized.
            uwrite!(self.src, "let ptr{tmp} = core::ptr::null_mut::<u8>();");
        } else if self.r#gen.in_import {
            // Import return areas are stored on the stack since this stack
            self.import_return_pointer_area_size = self.import_return_pointer_area_size.max(size);
            self.import_return_pointer_area_align =
                self.import_return_pointer_area_align.max(align);
            uwrite!(
                self.src,
                "let ptr{tmp} = ret_area.0.as_mut_ptr().cast::<u8>();"
            );
        } else {
            // Export return areas are stored in `static` memory as they need
            // to persist beyond the function call itself (and are cleaned-up in
            // `post-return`).
            self.r#gen.return_pointer_area_size = self.r#gen.return_pointer_area_size.max(size);
            self.r#gen.return_pointer_area_align = self.r#gen.return_pointer_area_align.max(align);
            uwriteln!(
                self.src,
                "let ptr{tmp} = (&raw mut _RET_AREA.0).cast::<u8>();"
            );
        }
        format!("ptr{tmp}")
    }

    fn sizes(&self) -> &SizeAlign {
        &self.r#gen.sizes
    }

    fn is_list_canonical(&self, _resolve: &Resolve, ty: &Type) -> bool {
        self.r#gen.is_list_canonical(ty)
    }

    fn emit(
        &mut self,
        resolve: &Resolve,
        inst: &Instruction<'_>,
        operands: &mut Vec<String>,
        results: &mut Vec<String>,
    ) {
        let mut top_as = |cvt: &str| {
            let mut s = operands.pop().unwrap();
            s.push_str(" as ");
            s.push_str(cvt);
            results.push(s);
        };

        match inst {
            Instruction::GetArg { nth } => results.push(self.params[*nth].clone()),
            Instruction::I32Const { val } => results.push(format!("{val}i32")),
            Instruction::ConstZero { tys } => {
                for ty in tys.iter() {
                    match ty {
                        WasmType::I32 => results.push("0i32".to_string()),
                        WasmType::I64 => results.push("0i64".to_string()),
                        WasmType::F32 => results.push("0.0f32".to_string()),
                        WasmType::F64 => results.push("0.0f64".to_string()),
                        WasmType::Pointer => results.push("::core::ptr::null_mut()".to_string()),
                        WasmType::PointerOrI64 => {
                            results.push("::core::mem::MaybeUninit::<u64>::zeroed()".to_string())
                        }
                        WasmType::Length => results.push("0usize".to_string()),
                    }
                }
            }

            Instruction::I64FromU64 | Instruction::I64FromS64 => {
                let s = operands.pop().unwrap();
                results.push(format!("{}({s})", self.r#gen.path_to_as_i64()));
            }
            Instruction::I32FromChar
            | Instruction::I32FromU8
            | Instruction::I32FromS8
            | Instruction::I32FromU16
            | Instruction::I32FromS16
            | Instruction::I32FromU32
            | Instruction::I32FromS32 => {
                let s = operands.pop().unwrap();
                results.push(format!("{}({s})", self.r#gen.path_to_as_i32()));
            }

            Instruction::CoreF32FromF32 => {
                let s = operands.pop().unwrap();
                results.push(format!("{}({s})", self.r#gen.path_to_as_f32()));
            }
            Instruction::CoreF64FromF64 => {
                let s = operands.pop().unwrap();
                results.push(format!("{}({s})", self.r#gen.path_to_as_f64()));
            }
            Instruction::F32FromCoreF32
            | Instruction::F64FromCoreF64
            | Instruction::S32FromI32
            | Instruction::S64FromI64 => {
                results.push(operands.pop().unwrap());
            }
            Instruction::S8FromI32 => top_as("i8"),
            Instruction::U8FromI32 => top_as("u8"),
            Instruction::S16FromI32 => top_as("i16"),
            Instruction::U16FromI32 => top_as("u16"),
            Instruction::U32FromI32 => top_as("u32"),
            Instruction::U64FromI64 => top_as("u64"),
            Instruction::CharFromI32 => {
                results.push(format!(
                    "{}({} as u32)",
                    self.r#gen.path_to_char_lift(),
                    operands[0]
                ));
            }

            Instruction::Bitcasts { casts } => crate::bitcast(casts, operands, results),

            Instruction::I32FromBool => {
                results.push(format!("match {} {{ true => 1, false => 0 }}", operands[0]));
            }
            Instruction::BoolFromI32 => {
                results.push(format!(
                    "{}({} as u8)",
                    self.r#gen.path_to_bool_lift(),
                    operands[0]
                ));
            }

            Instruction::FlagsLower { flags, .. } => {
                let tmp = self.tmp();
                self.push_str(&format!("let flags{} = {};\n", tmp, operands[0]));
                for i in 0..flags.repr().count() {
                    results.push(format!("(flags{}.bits() >> {}) as i32", tmp, i * 32));
                }
            }
            Instruction::FlagsLift { flags, ty, .. } => {
                let repr = RustFlagsRepr::new(flags);
                let name = self.r#gen.type_path(*ty, true);
                let mut result = format!("{name}::empty()");
                for (i, op) in operands.iter().enumerate() {
                    result.push_str(&format!(
                        " | {name}::from_bits_retain((({op} as {repr}) << {}) as _)",
                        i * 32
                    ));
                }
                results.push(result);
            }

            Instruction::HandleLower {
                handle: Handle::Own(_),
                ..
            } => {
                let op = &operands[0];
                let result = format!(
                    "({op}).take_handle(){cast}",
                    cast = if self.r#gen.r#gen.opts.symmetric {
                        " as *mut u8"
                    } else {
                        " as i32"
                    }
                );
                results.push(result);
            }

            Instruction::HandleLower {
                handle: Handle::Borrow(_),
                ..
            } => {
                let op = &operands[0];
                results.push(format!(
                    "({op}).handle(){cast}",
                    cast = if self.r#gen.r#gen.opts.symmetric {
                        " as *mut u8"
                    } else {
                        " as i32"
                    }
                ))
            }

            Instruction::HandleLift { handle, .. } => {
                let op = &operands[0];
                let (is_own, resource) = match handle {
                    Handle::Borrow(resource) => (false, resource),
                    Handle::Own(resource) => (true, resource),
                };

                let dealiased_resource = dealias(resolve, *resource);

                let name = self.r#gen.type_path(dealiased_resource, true);
                let result = if is_own {
                    format!(
                        "{name}::from_handle({op}{cast})",
                        cast = if self.r#gen.r#gen.opts.symmetric {
                            " as usize"
                        } else {
                            " as u32"
                        }
                    )
                } else if self.r#gen.is_exported_resource(*resource) {
                    // the symmetric ABI passes the pointer itself (usize), the
                    // canonical ABI an i32 which is zero extended
                    format!(
                        "{name}Borrow::lift(core::ptr::with_exposed_provenance({op}{cast} as usize))",
                        cast = if self.r#gen.r#gen.opts.symmetric {
                            ""
                        } else {
                            " as u32"
                        }
                    )
                } else {
                    let tmp = format!("handle{}", self.tmp());
                    self.handle_decls.push(format!("let {tmp};"));
                    // symmetric borrows are uncounted, the caller keeps the handle
                    let (wrap, wrap_end, deref) = if self.r#gen.r#gen.opts.symmetric {
                        ("::core::mem::ManuallyDrop::new(", ")", "*")
                    } else {
                        ("", "", "")
                    };
                    format!(
                        "{{\n
                            {tmp} = {wrap}{name}::from_handle({op}{cast}){wrap_end};
                            &{deref}{tmp}
                        }}",
                        cast = if self.r#gen.r#gen.opts.symmetric {
                            " as usize"
                        } else {
                            " as u32"
                        }
                    )
                };
                results.push(result);
            }

            Instruction::FutureLower { .. } => {
                let op = &operands[0];
                if self.r#gen.r#gen.opts.symmetric {
                    results.push(format!("({op}).take_handle() as *mut u8"))
                } else {
                    results.push(format!("({op}).take_handle() as i32"))
                }
            }

            Instruction::FutureLift { payload, .. } => {
                let async_support = self.r#gen.r#gen.async_support_path();
                let op = &operands[0];
                let name = match payload {
                    Some(ty) => self.r#gen.type_name_owned(ty),
                    None => "()".to_string(),
                };
                let path = self.r#gen.path_to_root();
                let recast = if self.r#gen.r#gen.opts.symmetric {
                    ""
                } else {
                    " as u32"
                };
                results.push(format!(
                    "{async_support}::FutureReader::new\
                        ({op}{recast}, &<{name} as {path}wit_future::FuturePayload>::VTABLE)"
                ));
            }

            Instruction::StreamLower { .. } => {
                let op = &operands[0];
                if self.r#gen.r#gen.opts.symmetric {
                    results.push(format!("({op}).take_handle() as *mut u8"))
                } else {
                    results.push(format!("({op}).take_handle() as i32"))
                }
            }

            Instruction::StreamLift { payload, .. } => {
                let async_support = self.r#gen.r#gen.async_support_path();
                let op = &operands[0];
                let name = match payload {
                    Some(ty) => self.r#gen.type_name_owned(ty),
                    None => "()".to_string(),
                };
                let path = self.r#gen.path_to_root();
                let recast = if self.r#gen.r#gen.opts.symmetric {
                    ""
                } else {
                    " as u32"
                };
                results.push(format!(
                    "{async_support}::StreamReader::new\
                     ({op}{recast}, &<{name} as {path}wit_stream::StreamPayload>::VTABLE)"
                ))
            }

            Instruction::ErrorContextLower { .. } => {
                let op = &operands[0];
                results.push(format!("({op}).handle() as i32"))
            }

            Instruction::ErrorContextLift { .. } => {
                let async_support = self.r#gen.r#gen.async_support_path();
                let op = &operands[0];
                results.push(format!(
                    "{async_support}::ErrorContext::from_handle({op} as u32)"
                ))
            }

            Instruction::RecordLower { ty, record, .. } => {
                self.record_lower(*ty, record, &operands[0], results);
            }
            Instruction::RecordLift { ty, record, .. } => {
                self.record_lift(*ty, record, operands, results);
            }

            Instruction::TupleLower { tuple, .. } => {
                self.tuple_lower(tuple, &operands[0], results);
            }
            Instruction::TupleLift { .. } => {
                self.tuple_lift(operands, results);
            }

            Instruction::VariantPayloadName => results.push("e".to_string()),

            Instruction::VariantLower {
                variant,
                results: result_types,
                ty,
                ..
            } => {
                let blocks = self
                    .blocks
                    .drain(self.blocks.len() - variant.cases.len()..)
                    .collect::<Vec<_>>();
                let name = self.typename_lower(*ty);
                let name = if name.contains("::") {
                    let tmp = self.tmp();
                    uwriteln!(self.src, "use {name} as V{tmp};");
                    format!("V{tmp}")
                } else {
                    name
                };
                self.let_results(result_types.len(), results);
                let op0 = &operands[0];
                self.push_str(&format!("match {op0} {{\n"));
                for (case, block) in variant.cases.iter().zip(blocks) {
                    let case_name = case.name.to_upper_camel_case();
                    self.push_str(&format!("{name}::{case_name}"));
                    if case.ty.is_some() {
                        self.push_str(&format!("(e) => {block},\n"));
                    } else {
                        self.push_str(&format!(" => {{\n{block}\n}}\n"));
                    }
                }
                if results.is_empty() {
                    self.push_str("}\n");
                } else {
                    self.push_str("};\n");
                }
            }

            Instruction::VariantLift { variant, ty, .. } => {
                let blocks = self
                    .blocks
                    .drain(self.blocks.len() - variant.cases.len()..)
                    .collect::<Vec<_>>();
                let op0 = &operands[0];
                let tmp = self.tmp();
                let name = self.typename_lift(*ty);
                let name = if name.contains("::") {
                    uwriteln!(self.src, "use {name} as V{tmp};");
                    format!("V{tmp}")
                } else {
                    name
                };
                uwriteln!(self.src, "let v{tmp} = match {op0} {{");
                for (i, (case, block)) in variant.cases.iter().zip(blocks).enumerate() {
                    if i == variant.cases.len() - 1 {
                        uwriteln!(
                            self.src,
                            "n => {{
                                debug_assert_eq!(n, {i}, \"invalid enum discriminant\");\
                            "
                        );
                    } else {
                        uwriteln!(self.src, "{i} => {{");
                    }
                    let case_name = case.name.to_upper_camel_case();
                    if case.ty.is_none() {
                        uwriteln!(self.src, "{name}::{case_name}");
                    } else {
                        uwriteln!(self.src, "let e{tmp} = {block};");
                        uwriteln!(self.src, "{name}::{case_name}(e{tmp})");
                    }
                    uwriteln!(self.src, "}}");
                }
                uwriteln!(self.src, "}};");
                results.push(format!("v{tmp}"));
            }

            Instruction::OptionLower {
                results: result_types,
                ..
            } => {
                let some = self.blocks.pop().unwrap();
                let none = self.blocks.pop().unwrap();
                self.let_results(result_types.len(), results);
                let operand = &operands[0];
                self.push_str(&format!(
                    "match {operand} {{
                        Some(e) => {some},
                        None => {{\n{none}\n}},
                    }};"
                ));
            }

            Instruction::OptionLift { .. } => {
                let some = self.blocks.pop().unwrap();
                let none = self.blocks.pop().unwrap();
                assert_eq!(none, "()");
                let operand = &operands[0];
                results.push(format!(
                    "match {operand} {{
                        0 => None,
                        1 => {{
                            let e = {some};
                            Some(e)
                        }}
                        _ => {invalid}(),
                    }}",
                    invalid = self.r#gen.path_to_invalid_enum_discriminant(),
                ));
            }

            Instruction::ResultLower {
                results: result_types,
                result,
                ..
            } => {
                let err = self.blocks.pop().unwrap();
                let ok = self.blocks.pop().unwrap();
                self.let_results(result_types.len(), results);
                let operand = &operands[0];
                let ok_binding = if result.ok.is_some() { "e" } else { "_" };
                let err_binding = if result.err.is_some() { "e" } else { "_" };
                self.push_str(&format!(
                    "match {operand} {{
                        Ok({ok_binding}) => {{ {ok} }},
                        Err({err_binding}) => {{ {err} }},
                    }};"
                ));
            }

            Instruction::ResultLift { .. } => {
                let err = self.blocks.pop().unwrap();
                let ok = self.blocks.pop().unwrap();
                let operand = &operands[0];
                results.push(format!(
                    "match {operand} {{
                        0 => {{
                            let e = {ok};
                            Ok(e)
                        }}
                        1 => {{
                            let e = {err};
                            Err(e)
                        }}
                        _ => {invalid}(),
                    }}",
                    invalid = self.r#gen.path_to_invalid_enum_discriminant(),
                ));
            }

            Instruction::EnumLower { .. } => {
                results.push(format!("{}.clone() as i32", operands[0]));
            }

            Instruction::EnumLift { enum_, ty, .. } => {
                let name = self.r#gen.type_path(*ty, true);
                let repr = int_repr(enum_.tag());
                let op = &operands[0];
                let result = format!("{name}::_lift({op} as {repr})");
                results.push(result);
            }

            Instruction::ListCanonLower { realloc, .. } => {
                let tmp = self.tmp();
                let val = format!("vec{tmp}");
                let ptr = format!("ptr{tmp}");
                let len = format!("len{tmp}");
                let vec = self.r#gen.path_to_vec();
                // The callee reads borrowed values after the lowering code has finished
                // (e.g. the strings of a list), so they must outlive the loop lowering them.
                let keepalive = !self.handover
                    && self.r#gen.needs_deallocate
                    && self.r#gen.in_import
                    && self.r#gen.r#gen.opts.symmetric;
                if keepalive {
                    let rt = self.r#gen.r#gen.runtime_path().to_string();
                    let op0 = operands.pop().unwrap();
                    self.push_str(&format!(
                        "let ({ptr}, {len}) = {rt}::keep_alive({op0}, &mut _deallocate);\n"
                    ));
                } else {
                    if !self.handover
                        && (realloc.is_none()
                            || (self.r#gen.in_import && self.r#gen.r#gen.opts.symmetric))
                    {
                        self.push_str(&format!("let {} = {};\n", val, operands[0]));
                    } else {
                        let op0 = operands.pop().unwrap();
                        self.push_str(&format!(
                            "let {val} = <_ as Into<{vec}<_>>>::into({op0}).into_boxed_slice();\n"
                        ));
                    }
                    self.push_str(&format!("let {ptr} = {val}.as_ptr().cast::<u8>();\n",));
                    self.push_str(&format!("let {len} = {val}.len();\n",));
                    if self.handover
                        || (realloc.is_some()
                            && !(self.r#gen.in_import && self.r#gen.r#gen.opts.symmetric))
                    {
                        self.push_str(&format!("::core::mem::forget({val});\n"));
                    }
                }
                results.push(format!("{ptr}.cast_mut()"));
                results.push(len);
            }

            Instruction::ListCanonLift { .. } => {
                let tmp = self.tmp();
                let len = format!("len{tmp}");
                self.push_str(&format!("let {len} = {};\n", operands[1]));
                let ptr = operands[0].clone();
                let vec = self.r#gen.path_to_vec();
                let result = if !self.r#gen.r#gen.opts.symmetric || self.r#gen.in_import {
                    format!(
                        "<_ as From<{vec}<_>>>::from({vec}::from_raw_parts({ptr}.cast(), {len}, {len}))"
                    )
                } else {
                    format!(
                        "unsafe {{ ::core::slice::from_raw_parts({ptr}.cast(), {len}) }}.to_vec()"
                    )
                };
                if self.r#gen.r#gen.opts.symmetric {
                    results.push(format!(
                        "if {len} == 0 {{ {vec}::new() }} else {{ {result} }}"
                    ));
                } else {
                    results.push(result);
                }
            }

            Instruction::StringLower { realloc } => {
                let tmp = self.tmp();
                let val = format!("vec{tmp}",);
                let ptr = format!("ptr{tmp}",);
                let len = format!("len{tmp}",);
                // see `ListCanonLower`
                let keepalive = !self.handover
                    && self.r#gen.needs_deallocate
                    && self.r#gen.in_import
                    && self.r#gen.r#gen.opts.symmetric;
                if keepalive {
                    let rt = self.r#gen.r#gen.runtime_path().to_string();
                    self.push_str(&format!(
                        "let ({ptr}, {len}) = {rt}::keep_alive({}, &mut _deallocate);\n",
                        operands[0]
                    ));
                } else {
                    if !self.handover
                        && (realloc.is_none()
                            || (self.r#gen.in_import && self.r#gen.r#gen.opts.symmetric))
                    {
                        self.push_str(&format!("let {} = {};\n", val, operands[0]));
                    } else {
                        let op0 = format!("{}.into_bytes()", operands[0]);
                        self.push_str(&format!("let {val} = ({op0}).into_boxed_slice();\n"));
                    }
                    self.push_str(&format!("let {ptr} = {val}.as_ptr().cast::<u8>();\n"));
                    self.push_str(&format!("let {len} = {val}.len();\n",));
                    if self.handover
                        || (realloc.is_some()
                            && !(self.r#gen.in_import && self.r#gen.r#gen.opts.symmetric))
                    {
                        self.push_str(&format!("::core::mem::forget({val});\n"));
                    }
                }
                results.push(format!("{ptr}.cast_mut()"));
                results.push(len);
            }

            Instruction::StringLift => {
                let tmp = self.tmp();
                let len = format!("len{tmp}");
                uwriteln!(self.src, "let {len} = {};", operands[1]);
                if self.r#gen.r#gen.opts.symmetric && !self.r#gen.in_import {
                    let string = self.r#gen.path_to_string();
                    uwriteln!(
                        self.src,
                        "let string{tmp} = {string}::from(::core::str::from_utf8(::core::slice::from_raw_parts({}, {len})).unwrap());",
                        operands[0],
                    );
                    results.push(format!("string{tmp}"));
                } else {
                    let vec = self.r#gen.path_to_vec();
                    if self.r#gen.r#gen.opts.symmetric {
                        // symmetric must not access zero page memory
                        uwriteln!(
                            self.src,
                            "let bytes{tmp} = if {len}>0 {{
                               {vec}::from_raw_parts({}.cast(), {len}, {len})
                            }} else {{ Default::default() }};",
                            operands[0]
                        );
                    } else {
                        uwriteln!(
                            self.src,
                            "let bytes{tmp} = {vec}::from_raw_parts({}.cast(), {len}, {len});",
                            operands[0],
                        );
                    }
                    if self.r#gen.r#gen.opts.raw_strings {
                        results.push(format!("bytes{tmp}"));
                    } else {
                        results.push(format!("{}(bytes{tmp})", self.r#gen.path_to_string_lift()));
                    }
                }
            }

            Instruction::ListLower { element, realloc } => {
                let alloc = self.r#gen.path_to_std_alloc_module();
                let rt = self.r#gen.r#gen.runtime_path().to_string();
                let body = self.blocks.pop().unwrap();
                let tmp = self.tmp();
                let vec = format!("vec{tmp}");
                let result = format!("result{tmp}");
                let layout = format!("layout{tmp}");
                let len = format!("len{tmp}");
                let cleanup = format!("_cleanup{tmp}");
                self.push_str(&format!(
                    "let {vec} = {operand0};\n",
                    operand0 = operands[0]
                ));
                self.push_str(&format!("let {len} = {vec}.len();\n"));
                let size = self.r#gen.sizes.size(element);
                let align = self.r#gen.sizes.align(element);
                self.push_str(&format!(
                    "let {layout} = {alloc}::Layout::from_size_align({vec}.len() * {}, {}).unwrap();\n",
                    size.format(POINTER_SIZE_EXPRESSION), align.format(POINTER_SIZE_EXPRESSION),
                ));
                self.push_str(&format!(
                    "let ({result}, {cleanup}) = {rt}::Cleanup::new({layout});"
                ));
                // `needs_deallocate` is only set while generating an imported function with list
                // parameters; the payload code of futures and streams has no `_deallocate` list.
                if self.r#gen.r#gen.opts.symmetric
                    && self.r#gen.in_import
                    && self.r#gen.needs_deallocate
                {
                    self.push_str(&format!(
                        "if !{result}.is_null() {{ _deallocate.push({result}, {layout}); }}\n"
                    ));
                }
                // self.push_str(&format!(
                //     "if ptr.is_null()\n{{\n{alloc}::handle_alloc_error({layout});\n}}\nptr\n}}",
                // ));
                // self.push_str("else {\n::core::ptr::null_mut()\n};\n");
                if realloc.is_none() && !self.handover {
                    // If an allocator isn't requested then we must clean up the
                    // allocation ourselves since our callee isn't taking
                    // ownership.
                    self.cleanup(&cleanup);
                } else {
                    uwriteln!(
                        self.src,
                        "if let Some(cleanup) = {cleanup} {{ cleanup.forget(); }}"
                    );
                }
                self.push_str(&format!("for (i, e) in {vec}.into_iter().enumerate() {{\n",));
                self.push_str(&format!(
                    "let base = {result}.add(i * {});\n",
                    size.format(POINTER_SIZE_EXPRESSION)
                ));
                self.push_str(&body);
                self.push_str("\n}\n");
                results.push(format!("{result}"));
                results.push(len);
            }

            Instruction::MapLower {
                key,
                value,
                realloc,
            } => {
                let alloc = self.r#gen.path_to_std_alloc_module();
                let rt = self.r#gen.r#gen.runtime_path().to_string();
                let wit_map = self.r#gen.r#gen.wit_map_path();
                let body = self.blocks.pop().unwrap();
                let tmp = self.tmp();
                let map = format!("map{tmp}");
                let result = format!("result{tmp}");
                let layout = format!("layout{tmp}");
                let len = format!("len{tmp}");
                let cleanup = format!("_cleanup{tmp}");
                self.push_str(&format!(
                    "let {map} = {operand0};\n",
                    operand0 = operands[0]
                ));
                self.push_str(&format!(
                    "let {len} = {{ use {wit_map} as _; {map}.wit_map_len() }};\n"
                ));
                let entry = self.map_entry_layout(key, value);
                self.push_str(&format!(
                    "let {layout} = {alloc}::Layout::from_size_align({len} * {}, {}).unwrap();\n",
                    entry.size.format(POINTER_SIZE_EXPRESSION),
                    entry.align.format(POINTER_SIZE_EXPRESSION),
                ));
                self.push_str(&format!(
                    "let ({result}, {cleanup}) = {rt}::Cleanup::new({layout});"
                ));
                if realloc.is_none() && !self.handover {
                    self.cleanup(&cleanup);
                } else {
                    uwriteln!(
                        self.src,
                        "if let Some(cleanup) = {cleanup} {{ cleanup.forget(); }}"
                    );
                    if self.r#gen.r#gen.opts.symmetric
                        && self.r#gen.in_import
                        && self.r#gen.needs_deallocate
                    {
                        // same as for lists: free it after the call
                        uwriteln!(
                            self.src,
                            "if !{result}.is_null() {{ _deallocate.push({result}, {layout}); }}"
                        );
                    }
                }
                self.push_str(&format!(
                    "for (i, (map_key, map_value)) in {map}.into_iter().enumerate() {{\n"
                ));
                self.push_str(&format!(
                    "let base = {result}.add(i * {});\n",
                    entry.size.format(POINTER_SIZE_EXPRESSION)
                ));
                self.push_str(&body);
                self.push_str("\n}\n");
                results.push(format!("{result}"));
                results.push(len);
            }

            Instruction::FixedLengthListLowerToMemory {
                element,
                size: _,
                id: _,
            } => {
                let body = self.blocks.pop().unwrap();
                let vec = operands[0].clone();
                let target = operands[1].clone();
                let size = self.r#gen.sizes.size(element);
                self.push_str(&format!("for (i, e) in {vec}.into_iter().enumerate() {{\n",));
                self.push_str(&format!(
                    "let base = {target}.add(i * {});\n",
                    size.format(POINTER_SIZE_EXPRESSION)
                ));
                self.push_str(&body);
                self.push_str("\n}\n");
            }

            Instruction::ListLift { element, .. } => {
                let body = self.blocks.pop().unwrap();
                let tmp = self.tmp();
                let size = self.r#gen.sizes.size(element);
                let align = self.r#gen.sizes.align(element);
                let len = format!("len{tmp}");
                let base = format!("base{tmp}");
                let result = format!("result{tmp}");
                self.push_str(&format!(
                    "let {base} = {operand0};\n",
                    operand0 = operands[0]
                ));
                self.push_str(&format!(
                    "let {len} = {operand1};\n",
                    operand1 = operands[1]
                ));
                let vec = self.r#gen.path_to_vec();
                self.push_str(&format!(
                    "let mut {result} = {vec}::with_capacity({len});\n",
                ));

                uwriteln!(self.src, "for i in 0..{len} {{");
                uwriteln!(
                    self.src,
                    "let base = {base}.add(i * {size});",
                    size = size.format(POINTER_SIZE_EXPRESSION)
                );
                uwriteln!(self.src, "let e{tmp} = {body};");
                uwriteln!(self.src, "{result}.push(e{tmp});");
                uwriteln!(self.src, "}}");
                results.push(result);
                if !self.r#gen.r#gen.opts.symmetric || self.r#gen.in_import {
                    let dealloc = self.r#gen.path_to_cabi_dealloc();
                    self.push_str(&format!(
                        "{dealloc}({base}, {len} * {size}, {align});\n",
                        size = size.format(POINTER_SIZE_EXPRESSION),
                        align = align.format(POINTER_SIZE_EXPRESSION)
                    ));
                }
            }

            Instruction::MapLift { key, value, .. } => {
                let body = self.blocks.pop().unwrap();
                let tmp = self.tmp();
                let entry = self.map_entry_layout(key, value);
                let len = format!("len{tmp}");
                let base = format!("base{tmp}");
                let result = format!("result{tmp}");
                let wit_map = self.r#gen.r#gen.wit_map_path();
                self.push_str(&format!(
                    "let {base} = {operand0};\n",
                    operand0 = operands[0]
                ));
                self.push_str(&format!(
                    "let {len} = {operand1};\n",
                    operand1 = operands[1]
                ));
                uwriteln!(
                    self.src,
                    "let mut {result} = {wit_map}::wit_map_new({len});"
                );
                uwriteln!(self.src, "for i in 0..{len} {{");
                uwriteln!(
                    self.src,
                    "let base = {base}.add(i * {size});",
                    size = entry.size.format(POINTER_SIZE_EXPRESSION),
                );
                uwriteln!(self.src, "let (map_key, map_value) = {body};");
                uwriteln!(
                    self.src,
                    "{wit_map}::wit_map_push(&mut {result}, map_key, map_value);"
                );
                uwriteln!(self.src, "}}");
                results.push(result);
                // same as for lists: the caller owns the arguments
                if !self.r#gen.r#gen.opts.symmetric || self.r#gen.in_import {
                    let dealloc = self.r#gen.path_to_cabi_dealloc();
                    self.push_str(&format!(
                        "{dealloc}({base}, {len} * {size}, {align});\n",
                        size = entry.size.format(POINTER_SIZE_EXPRESSION),
                        align = entry.align.format(POINTER_SIZE_EXPRESSION),
                    ));
                }
            }

            Instruction::IterElem { .. } => results.push("e".to_string()),

            Instruction::IterMapKey { .. } => results.push("map_key".to_string()),

            Instruction::IterMapValue { .. } => results.push("map_value".to_string()),

            Instruction::IterBasePointer => results.push("base".to_string()),

            Instruction::CallWasm {
                name,
                sig,
                module_prefix,
                func,
                ..
            } => {
                let module_prefix = if let Some(prefix) = self.r#gen.r#gen.import_prefix.as_ref() {
                    let combined_prefix = prefix.clone() + module_prefix;
                    std::borrow::Cow::Owned(combined_prefix)
                } else {
                    std::borrow::Cow::Borrowed(*module_prefix)
                };
                let funcname = self.declare_import(
                    module_prefix.as_ref(),
                    name,
                    &sig.params,
                    &sig.results,
                    Some(func),
                );

                // ... then call the function with all our operands
                let async_ = func.kind.is_async()
                    && !sig.results.is_empty()
                    && self.r#gen.r#gen.opts.symmetric;
                if async_ {
                    // an integer, because a pointer living across the await would prevent `Send`
                    self.push_str("let wait_for = ");
                    results.push(String::new());
                } else if !sig.results.is_empty() {
                    self.push_str("let ret = ");
                    results.push("ret".to_string());
                }
                self.push_str(&funcname);
                self.push_str("(");
                self.push_str(&operands.join(", "));
                if async_ {
                    self.push_str(") as usize;\n");
                    let retptr = operands.last().filter(|_| sig.retptr);
                    if let Some(ptr) = retptr {
                        // same reason, the closure below captures it
                        uwriteln!(self.src, "let result_ptr = {ptr} as usize;");
                    }
                    // The closure (completed by `Instruction::Return`) lifts the
                    // results. It is called as well if the call completed, but
                    // the future is dropped, to drop the results.
                    let async_support = self.r#gen.r#gen.async_support_path();
                    uwriteln!(
                        self.src,
                        "{async_support}::await_result(wait_for, move || {{"
                    );
                    if let Some(ptr) = retptr {
                        uwriteln!(self.src, "let {ptr} = result_ptr as *mut u8;");
                    }
                    self.lifting_results = true;
                } else {
                    self.push_str(");\n");
                }
                // `_deallocate` is dropped at the end of the function
                self.r#gen.needs_deallocate = false;
            }

            Instruction::CallInterface { func, async_ } => {
                let mut prev_src = mem::replace(self.src.as_mut_string(), String::new());

                // Symmetric async exports: the arguments are lifted before the
                // task is created (by `start_task`), so the task owns them even
                // before it starts (it can be queued by backpressure), and
                // dropping it when it is cancelled drops them. Not done for
                // borrowed handles of imported resources (`handle_decls`), those
                // stay inside of the task.
                let mut call_operands = operands.clone();
                if self.r#gen.r#gen.opts.symmetric && *async_ && self.handle_decls.is_empty() {
                    self.push_str(&mem::take(&mut prev_src));
                    for operand in call_operands.iter_mut() {
                        let param = format!("param{}", self.tmp());
                        uwriteln!(self.src, "let {param} = {operand};");
                        *operand = param;
                    }
                    let async_support = self.r#gen.r#gen.async_support_path();
                    uwriteln!(self.src, "{async_support}::start_task(async move {{");
                    uwriteln!(
                        self.src,
                        "let _task_cancel = {async_support}::TaskCancelOnDrop::new();"
                    );
                    self.task_started = true;
                }

                self.let_results(usize::from(func.result.is_some()), results);
                // If this function has a result and it's async, then after
                // this instruction the result is going to be lowered. This
                // lowering must happen in terms of `&T`, so force the result
                // of this expression to have `&` in front.
                if func.result.is_some() && *async_ && !self.r#gen.r#gen.opts.symmetric {
                    self.push_str("&");
                }

                // Force evaluation of all arguments to happen in a sub-block
                // for this call. This is where `handle_decls` are pushed to
                // ensure that they're scoped to just this block. Additionally
                // this is where `prev_src` is pushed, just before the call.
                //
                // The purpose of this is to force `borrow<T>` arguments to get
                // dropped before the call to `task.return` that will happen
                // after an async call. For normal calls this happens because
                // the result of this function is returned directly, but for
                // async calls the return happens as part of this function as
                // a call to `task.return` via the `AsyncTaskReturn`
                // instruction.
                self.push_str("{\n");
                for decl in self.handle_decls.drain(..) {
                    self.src.push_str(&decl);
                }
                self.push_str(&prev_src);
                let constructor_type = match &func.kind {
                    FunctionKind::Freestanding
                    | FunctionKind::AsyncFreestanding
                    | FunctionKind::Getter
                    | FunctionKind::Method(_)
                    | FunctionKind::MethodGetter(_)
                    | FunctionKind::Static(_)
                    | FunctionKind::StaticGetter(_)
                    | FunctionKind::AsyncMethod(_)
                    | FunctionKind::AsyncStatic(_) => {
                        self.push_str(&format!("T_::{}", to_rust_ident(func.item_name())));
                        None
                    }
                    FunctionKind::Setter
                    | FunctionKind::MethodSetter(_)
                    | FunctionKind::StaticSetter(_) => {
                        self.push_str(&format!(
                            "T_::{}",
                            to_rust_ident(&format!("set-{}", func.item_name()))
                        ));
                        None
                    }
                    FunctionKind::Constructor(ty) => {
                        let return_type =
                            classify_constructor_return_type(resolve, *ty, &func.result);
                        let ty = resolve.types[*ty]
                            .name
                            .as_deref()
                            .unwrap()
                            .to_upper_camel_case();

                        match return_type {
                            ConstructorReturnType::Self_ => {
                                self.push_str(&format!("{ty}::new(T_::new"));
                            }
                            ConstructorReturnType::Result { .. } => {
                                self.push_str(&format!("T_::new"));
                            }
                        }

                        Some((ty, return_type))
                    }
                };
                self.push_str("(");
                for (i, operand) in call_operands.iter().enumerate() {
                    if i > 0 {
                        self.push_str(", ");
                    }

                    self.push_str(operand);

                    // Automatically convert `Borrow<'_, AResource>` to
                    // `&Self` since traits have `&self` as their
                    // first arguments.
                    if i == 0
                        && matches!(
                            func.kind,
                            FunctionKind::Method(_)
                                | FunctionKind::AsyncMethod(_)
                                | FunctionKind::MethodGetter(_)
                                | FunctionKind::MethodSetter(_)
                        )
                    {
                        self.push_str(".get()")
                    }
                }
                self.push_str(")");
                if *async_ {
                    self.push_str(".await");
                }
                match constructor_type {
                    Some((_, ConstructorReturnType::Self_)) => self.push_str(")"),
                    Some((ty, ConstructorReturnType::Result { .. })) => {
                        self.push_str(&format!(".map({ty}::new)"))
                    }
                    None => {}
                }
                self.push_str("\n};\n");
            }

            Instruction::AsyncTaskReturn { name, params } => {
                let func = self.declare_import("", name, params, &[], None);

                uwriteln!(self.src, "_task_cancel.forget();");
                uwriteln!(self.src, "{func}({});", operands.join(", "));
            }

            Instruction::Flush { amt } => {
                for i in 0..*amt {
                    let tmp = self.tmp();
                    let result = format!("result{tmp}");
                    uwriteln!(self.src, "let {result} = {};", operands[i]);
                    results.push(result);
                }
            }

            Instruction::Return { amt, .. } => {
                assert!(self.return_self.is_none() || *amt == 0);

                if mem::take(&mut self.lifting_results) {
                    // see `CallWasm`
                    assert!(*amt <= 1);
                    let result = operands.first().map_or("", |s| s.as_str());
                    uwrite!(self.src, "{result}\n}}).await");
                    if self.return_self.is_some() {
                        self.push_str(";\nself");
                    }
                    self.push_str("\n");
                    return;
                }

                match amt {
                    0 => {
                        if self.return_self.is_some() {
                            self.push_str("self\n");
                        }
                    }
                    1 => {
                        self.push_str(&operands[0]);
                        self.push_str("\n");
                    }
                    _ => {
                        self.push_str("(");
                        self.push_str(&operands.join(", "));
                        self.push_str(")\n");
                    }
                }
            }

            Instruction::I32Load { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = *{}.add({offset}).cast::<i32>();",
                    operands[0],
                    offset = offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }
            Instruction::I32Load8U { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = i32::from(*{0}.add({offset}).cast::<u8>());",
                    operands[0],
                    offset = offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }
            Instruction::I32Load8S { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = i32::from(*{}.add({offset}).cast::<i8>());",
                    operands[0],
                    offset = offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }
            Instruction::I32Load16U { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = i32::from(*{}.add({offset}).cast::<u16>());",
                    operands[0],
                    offset = offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }
            Instruction::I32Load16S { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = i32::from(*{}.add({offset}).cast::<i16>());",
                    operands[0],
                    offset = offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }
            Instruction::I64Load { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = *{}.add({offset}).cast::<i64>();",
                    operands[0],
                    offset = offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }
            Instruction::F32Load { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = *{}.add({offset}).cast::<f32>();",
                    operands[0],
                    offset = offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }
            Instruction::F64Load { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = *{}.add({offset}).cast::<f64>();",
                    operands[0],
                    offset = offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }

            Instruction::PointerLoad { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = *{}.add({offset}).cast::<*mut u8>();",
                    operands[0],
                    offset = offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }
            Instruction::LengthLoad { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "let l{tmp} = *{}.add({}).cast::<usize>();",
                    operands[0],
                    offset.format_term(POINTER_SIZE_EXPRESSION, true)
                );
                results.push(format!("l{tmp}"));
            }

            Instruction::I32Store { offset } => {
                self.push_str(&format!(
                    "*{}.add({}).cast::<i32>() = {};\n",
                    operands[1],
                    offset.format_term(POINTER_SIZE_EXPRESSION, true),
                    operands[0]
                ));
            }
            Instruction::I32Store8 { offset } => {
                self.push_str(&format!(
                    "*{}.add({}).cast::<u8>() = ({}) as u8;\n",
                    operands[1],
                    offset.format_term(POINTER_SIZE_EXPRESSION, true),
                    operands[0]
                ));
            }
            Instruction::I32Store16 { offset } => {
                self.push_str(&format!(
                    "*{}.add({}).cast::<u16>() = ({}) as u16;\n",
                    operands[1],
                    offset.format_term(POINTER_SIZE_EXPRESSION, true),
                    operands[0]
                ));
            }
            Instruction::I64Store { offset } => {
                self.push_str(&format!(
                    "*{}.add({}).cast::<i64>() = {};\n",
                    operands[1],
                    offset.format_term(POINTER_SIZE_EXPRESSION, true),
                    operands[0]
                ));
            }
            Instruction::F32Store { offset } => {
                self.push_str(&format!(
                    "*{}.add({}).cast::<f32>() = {};\n",
                    operands[1],
                    offset.format_term(POINTER_SIZE_EXPRESSION, true),
                    operands[0]
                ));
            }
            Instruction::F64Store { offset } => {
                self.push_str(&format!(
                    "*{}.add({}).cast::<f64>() = {};\n",
                    operands[1],
                    offset.format_term(POINTER_SIZE_EXPRESSION, true),
                    operands[0]
                ));
            }

            Instruction::PointerStore { offset } => {
                self.push_str(&format!(
                    "*{}.add({}).cast::<*mut u8>() = {};\n",
                    operands[1],
                    offset.format_term(POINTER_SIZE_EXPRESSION, true),
                    operands[0]
                ));
            }
            Instruction::LengthStore { offset } => {
                self.push_str(&format!(
                    "*{}.add({}).cast::<usize>() = {};\n",
                    operands[1],
                    offset.format_term(POINTER_SIZE_EXPRESSION, true),
                    operands[0]
                ));
            }

            Instruction::Malloc { .. } => unimplemented!(),

            Instruction::GuestDeallocate { size, align } => {
                let dealloc = self.r#gen.path_to_cabi_dealloc();
                self.push_str(&format!(
                    "{dealloc}({op}, {size}, {align});\n",
                    op = operands[0],
                    size = size.format_term(POINTER_SIZE_EXPRESSION, true),
                    align = align.format(POINTER_SIZE_EXPRESSION)
                ));
            }

            Instruction::GuestDeallocateString => {
                let dealloc = self.r#gen.path_to_cabi_dealloc();
                self.push_str(&format!(
                    "{dealloc}({op0}, {op1}, 1);\n",
                    op0 = operands[0],
                    op1 = operands[1],
                ));
            }

            Instruction::GuestDeallocateVariant { blocks } => {
                let max = blocks - 1;
                let blocks = self
                    .blocks
                    .drain(self.blocks.len() - blocks..)
                    .collect::<Vec<_>>();
                let op0 = &operands[0];
                self.src.push_str(&format!("match {op0} {{\n"));
                for (i, block) in blocks.into_iter().enumerate() {
                    let pat = if i == max {
                        String::from("_")
                    } else {
                        i.to_string()
                    };
                    self.src.push_str(&format!("{pat} => {block},\n"));
                }
                self.src.push_str("}\n");
            }

            Instruction::GuestDeallocateList { element } => {
                let body = self.blocks.pop().unwrap();
                let tmp = self.tmp();
                let size = self.r#gen.sizes.size(element);
                let align = self.r#gen.sizes.align(element);
                let len = format!("len{tmp}");
                let base = format!("base{tmp}");
                self.push_str(&format!(
                    "let {base} = {operand0};\n",
                    operand0 = operands[0]
                ));
                self.push_str(&format!(
                    "let {len} = {operand1};\n",
                    operand1 = operands[1]
                ));

                if body != "()" {
                    self.push_str("for i in 0..");
                    self.push_str(&len);
                    self.push_str(" {\n");
                    self.push_str("let base = ");
                    self.push_str(&base);
                    self.push_str(".add(i * ");
                    self.push_str(&size.format(POINTER_SIZE_EXPRESSION));
                    self.push_str(");\n");
                    self.push_str(&body);
                    self.push_str("\n}\n");
                }
                let dealloc = self.r#gen.path_to_cabi_dealloc();
                self.push_str(&format!(
                    "{dealloc}({base}, {len} * {size}, {align});\n",
                    size = size.format(POINTER_SIZE_EXPRESSION),
                    align = align.format(POINTER_SIZE_EXPRESSION)
                ));
            }

            Instruction::GuestDeallocateMap { key, value } => {
                let body = self.blocks.pop().unwrap();
                let tmp = self.tmp();
                let entry = self.map_entry_layout(key, value);
                let len = format!("len{tmp}");
                let base = format!("base{tmp}");
                self.push_str(&format!(
                    "let {base} = {operand0};\n",
                    operand0 = operands[0]
                ));
                self.push_str(&format!(
                    "let {len} = {operand1};\n",
                    operand1 = operands[1]
                ));

                if body != "()" {
                    self.push_str("for i in 0..");
                    self.push_str(&len);
                    self.push_str(" {\n");
                    self.push_str("let base = ");
                    self.push_str(&base);
                    self.push_str(".add(i * ");
                    self.push_str(&entry.size.format(POINTER_SIZE_EXPRESSION));
                    self.push_str(");\n");
                    self.push_str(&body);
                    self.push_str("\n}\n");
                }
                let dealloc = self.r#gen.path_to_cabi_dealloc();
                self.push_str(&format!(
                    "{dealloc}({base}, {len} * {size}, {align});\n",
                    size = entry.size.format(POINTER_SIZE_EXPRESSION),
                    align = entry.align.format(POINTER_SIZE_EXPRESSION)
                ));
            }

            Instruction::DropHandle { .. } => {
                uwriteln!(self.src, "let _ = {};", operands[0]);
            }
            Instruction::FixedLengthListLift {
                element: _,
                size,
                id: _,
            } => {
                let tmp = self.tmp();
                let result = format!("result{tmp}");
                self.push_str(&format!("let {result} = [",));
                for a in operands.drain(0..(*size as usize)) {
                    self.push_str(&a);
                    self.push_str(", ");
                }
                self.push_str("];\n");
                results.push(result);
            }
            Instruction::FixedLengthListLower {
                element: _,
                size,
                id: _,
            } => {
                for i in 0..(*size as usize) {
                    results.push(format!("{}[{i}]", operands[0]));
                }
            }
            Instruction::FixedLengthListLiftFromMemory {
                element,
                size,
                id: _,
            } => {
                let body = self.blocks.pop().unwrap();
                let elemsize = self
                    .r#gen
                    .sizes
                    .size(element)
                    .format(POINTER_SIZE_EXPRESSION);
                let base = operands[0].clone();
                let tmp = self.tmp();
                let index_var = format!("idx{tmp}");
                self.push_str(&format!(
                    " let array{tmp}: [_; {size}] = core::array::from_fn(|{index_var}| {{
                            let base = {base}.add({index_var} * {elemsize});
                            {body}
                        }});"
                ));
                let result = format!("array{tmp}");
                results.push(result);
            }
        }
    }
}
