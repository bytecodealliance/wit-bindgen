//! Lean 4 guest bindings generator.
//!
//! Lean compiles to C, so this generator is a thin layer over the C bindings
//! generator in `wit-bindgen-c`: that generator is run unchanged for all of
//! the canonical ABI work (lifting, lowering, `cabi_realloc`, the component
//! type object), and this crate adds two files on top of its output:
//!
//! * `<World>.lean`: Lean types for the WIT types, `@[extern]` declarations
//!   for imported functions and signatures for exported functions.
//! * `<world>_lean.c`: a bridge converting between the C structures of the C
//!   bindings and Lean objects, implementing the C export stubs by calling the
//!   Lean implementation and the Lean import declarations by calling the C
//!   import stubs.
//!
//! See `README.md` for the Lean-side conventions.

mod abi;
mod async_;
mod bridge;
mod error_context;
mod lean_gen;
mod names;
mod repr;
mod threading;

use anyhow::{Result, bail};
use heck::ToSnakeCase;
use std::collections::HashMap;
use wit_bindgen_core::{Files, WorldGenerator, wit_parser::*};
use wit_component::StringEncoding;

#[derive(Default, Debug, Clone)]
#[cfg_attr(feature = "clap", derive(clap::Parser))]
#[cfg_attr(feature = "clap", group(id = "LeanOpts"))]
pub struct Opts {
    /// Name of the Lean module whose initializer is run before the first call
    /// into Lean, which should (transitively) import the module with the
    /// implementations of all exported functions.
    #[cfg_attr(
        feature = "clap",
        arg(long, default_value = "Main", value_name = "MODULE")
    )]
    pub init_module: String,

    /// Name of the Lean namespace, and of the generated module, that the
    /// bindings are placed in. Defaults to the name of the world.
    #[cfg_attr(feature = "clap", arg(long, value_name = "NAME"))]
    pub lean_namespace: Option<String>,

    /// Bind async imports with the async lowering: the Lean function starts
    /// the call and returns a `Subtask`, whose result is retrieved once the
    /// call has returned. Imports listed with `--sync` are still bound
    /// blocking.
    #[cfg_attr(feature = "clap", arg(long))]
    pub async_imports: bool,

    /// Bind async exports with the async lift: the Lean implementation is a
    /// step of a task, which hands its result over with the function it is
    /// given and chooses how to continue with `Next`. Exports listed with
    /// `--sync` are still bound blocking.
    #[cfg_attr(feature = "clap", arg(long))]
    pub async_exports: bool,

    #[cfg_attr(feature = "clap", clap(flatten))]
    pub c: wit_bindgen_c::Opts,
}

impl Opts {
    pub fn build(&self) -> Box<dyn WorldGenerator> {
        let mut opts = self.clone();
        if opts.init_module.is_empty() {
            opts.init_module = "Main".to_string();
        }
        // The bridge relies on the uniform by-pointer signatures.
        opts.c.no_sig_flattening = true;
        // Lean code is not suspendable, so async functions are lifted and
        // lowered synchronously: an async import blocks until it returns and
        // an async export runs to completion. Either direction is only bound
        // async on request, and a single one is made sync once the world is
        // known.
        if !opts.async_imports && !opts.async_exports {
            opts.c.async_.push("all");
        }
        Box::new(Lean {
            c: opts.c.build_generator(),
            opts,
        })
    }
}

struct Lean {
    c: wit_bindgen_c::C,
    opts: Opts,
}

/// Everything the Lean and C emitters need to know about the world.
pub(crate) struct Ctx<'a> {
    resolve: &'a Resolve,
    world: WorldId,
    c: &'a wit_bindgen_c::C,
    opts: &'a Opts,
    /// Root Lean namespace, e.g. `Test`.
    root: String,
    /// Lean namespace of each interface within the root.
    ifaces: HashMap<InterfaceId, String>,
}

/// A function of the world, along with where it lives.
/// The resources defined by the interfaces among `items`.
fn resources<'a>(
    resolve: &Resolve,
    items: impl Iterator<Item = &'a WorldItem>,
) -> std::collections::HashSet<TypeId> {
    let mut found = std::collections::HashSet::new();
    for item in items {
        if let WorldItem::Interface { id, .. } = item {
            for ty in resolve.interfaces[*id].types.values() {
                if matches!(resolve.types[*ty].kind, TypeDefKind::Resource) {
                    found.insert(*ty);
                }
            }
        }
    }
    found
}

pub(crate) struct FuncRef<'a> {
    pub in_import: bool,
    pub key: Option<&'a WorldKey>,
    pub iface: Option<InterfaceId>,
    pub func: &'a Function,
    /// Whether this is bound with the async ABI: an import lowered async or
    /// an export lifted async.
    pub is_async: bool,
}

impl<'a> Ctx<'a> {
    fn new(
        resolve: &'a Resolve,
        world: WorldId,
        c: &'a wit_bindgen_c::C,
        opts: &'a Opts,
    ) -> Ctx<'a> {
        let root = names::namespace(
            opts.lean_namespace
                .as_deref()
                .unwrap_or(&resolve.worlds[world].name),
        );

        let mut candidates = Vec::new();
        for item in resolve.worlds[world]
            .imports
            .iter()
            .chain(resolve.worlds[world].exports.iter())
        {
            if let (key, WorldItem::Interface { id, .. }) = item {
                let iface = &resolve.interfaces[*id];
                let name = match key {
                    WorldKey::Name(name) => name.clone(),
                    WorldKey::Interface(_) => iface.name.clone().unwrap(),
                };
                if !candidates.iter().any(|(i, _, _)| i == id) {
                    candidates.push((*id, name, iface.package));
                }
            }
        }
        let mut ifaces = HashMap::new();
        for (id, name, pkg) in candidates.iter() {
            // Importing and exporting the same interface yields distinct ids
            // with the same name and package, which share a namespace.
            let clashes = candidates
                .iter()
                .any(|(_, other_name, other_pkg)| other_name == name && other_pkg != pkg);
            let mut ns = String::new();
            if clashes {
                if let Some(pkg) = pkg {
                    let pkg = &resolve.packages[*pkg].name;
                    ns.push_str(&names::namespace(&pkg.namespace));
                    ns.push_str(&names::namespace(&pkg.name));
                    if let Some(v) = &pkg.version {
                        ns.push_str(&format!("V{}", v.to_string().replace(['.', '-', '+'], "_")));
                    }
                }
            }
            ns.push_str(&names::namespace(name));
            ifaces.insert(*id, ns);
        }

        let exported = resources(resolve, resolve.worlds[world].exports.values());
        let imported = resources(resolve, resolve.worlds[world].imports.values());
        let both = exported.intersection(&imported).copied().collect();
        repr::set_exported_resources(exported, both);
        repr::set_export_side(false);

        Ctx {
            resolve,
            world,
            c,
            opts,
            root,
            ifaces,
        }
    }

    /// All functions of the world, imports first.
    pub fn funcs(&self) -> Vec<FuncRef<'a>> {
        let mut funcs = Vec::new();
        let world = &self.resolve.worlds[self.world];
        for (in_import, items) in [(true, &world.imports), (false, &world.exports)] {
            for (key, item) in items.iter() {
                match item {
                    WorldItem::Function(func) => funcs.push(FuncRef {
                        in_import,
                        key: None,
                        iface: None,
                        func,
                        is_async: self.c.is_async(self.resolve, None, func, in_import),
                    }),
                    WorldItem::Interface { id, .. } => {
                        for (_, func) in self.resolve.interfaces[*id].functions.iter() {
                            funcs.push(FuncRef {
                                in_import,
                                key: Some(key),
                                iface: Some(*id),
                                func,
                                is_async: self.c.is_async(self.resolve, Some(key), func, in_import),
                            });
                        }
                    }
                    WorldItem::Type { .. } => {}
                }
            }
        }
        funcs
    }

    /// Whether the world has imports bound with the async lowering.
    pub fn has_async_imports(&self) -> bool {
        self.funcs().iter().any(|f| f.in_import && f.is_async)
    }

    /// Whether the world has exports bound with the async lift.
    pub fn has_async_exports(&self) -> bool {
        self.funcs().iter().any(|f| !f.in_import && f.is_async)
    }

    /// Name of the C function for `f`, as chosen by the C generator.
    pub fn c_func_name(&self, f: &FuncRef) -> String {
        wit_bindgen_c::c_func_name(
            f.in_import,
            self.resolve,
            self.c.world_name(),
            f.key,
            f.func,
            self.c.renamed_interfaces(),
        )
    }

    /// Fully qualified Lean namespace holding items owned by `iface`.
    pub fn namespace_of(&self, iface: Option<InterfaceId>) -> String {
        match iface {
            Some(id) => format!("{}.{}", self.root, self.ifaces[&id]),
            None => self.root.clone(),
        }
    }

    /// Name of the C source file implementing the bridge.
    pub fn bridge_file(&self) -> String {
        format!("{}_lean.c", self.c.world_name().to_snake_case())
    }

    /// Name of the Lean source file with the bindings.
    pub fn lean_file(&self) -> String {
        format!("{}.lean", self.root.replace('.', "/"))
    }
}

/// Reports world contents that are not supported yet in one place.
fn check_supported(ctx: &Ctx) -> Result<()> {
    for f in ctx.funcs() {
        match f.func.kind {
            FunctionKind::Freestanding
            | FunctionKind::Method(_)
            | FunctionKind::Static(_)
            | FunctionKind::Constructor(_)
            | FunctionKind::Getter
            | FunctionKind::Setter
            | FunctionKind::MethodGetter(_)
            | FunctionKind::MethodSetter(_)
            | FunctionKind::StaticGetter(_)
            | FunctionKind::StaticSetter(_)
            | FunctionKind::AsyncFreestanding
            | FunctionKind::AsyncMethod(_)
            | FunctionKind::AsyncStatic(_) => {}
        }
    }
    Ok(())
}

impl WorldGenerator for Lean {
    fn preprocess(&mut self, resolve: &Resolve, world: WorldId) -> Result<()> {
        if self.opts.c.string_encoding != StringEncoding::UTF8 {
            bail!("the Lean generator only supports UTF-8 strings");
        }
        if self.opts.async_imports != self.opts.async_exports {
            let world_ref = &resolve.worlds[world];
            // The direction not bound async is made sync function by function.
            let (items, direction) = if self.opts.async_imports {
                (&world_ref.exports, "export")
            } else {
                (&world_ref.imports, "import")
            };
            for (key, item) in items.iter() {
                match item {
                    WorldItem::Function(func) => {
                        self.c.push_sync(&format!("{direction}:{}", func.name))
                    }
                    WorldItem::Interface { id, .. } => {
                        for func in resolve.interfaces[*id].functions.values() {
                            self.c.push_sync(&format!(
                                "{direction}:{}#{}",
                                resolve.name_world_key(key),
                                func.name
                            ));
                        }
                    }
                    WorldItem::Type { .. } => {}
                }
            }
        }
        self.c.preprocess(resolve, world)
    }

    fn import_interface(
        &mut self,
        resolve: &Resolve,
        name: &WorldKey,
        iface: InterfaceId,
        files: &mut Files,
    ) -> Result<()> {
        self.c.import_interface(resolve, name, iface, files)
    }

    fn pre_export_interface(&mut self, resolve: &Resolve, files: &mut Files) -> Result<()> {
        self.c.pre_export_interface(resolve, files)
    }

    fn export_interface(
        &mut self,
        resolve: &Resolve,
        name: &WorldKey,
        iface: InterfaceId,
        files: &mut Files,
    ) -> Result<()> {
        self.c.export_interface(resolve, name, iface, files)
    }

    fn import_funcs(
        &mut self,
        resolve: &Resolve,
        world: WorldId,
        funcs: &[(&str, &Function)],
        files: &mut Files,
    ) -> Result<()> {
        self.c.import_funcs(resolve, world, funcs, files)
    }

    fn export_funcs(
        &mut self,
        resolve: &Resolve,
        world: WorldId,
        funcs: &[(&str, &Function)],
        files: &mut Files,
    ) -> Result<()> {
        self.c.export_funcs(resolve, world, funcs, files)
    }

    fn import_types(
        &mut self,
        resolve: &Resolve,
        world: WorldId,
        types: &[(&str, TypeId)],
        files: &mut Files,
    ) -> Result<()> {
        self.c.import_types(resolve, world, types, files)
    }

    fn finish(&mut self, resolve: &Resolve, world: WorldId, files: &mut Files) -> Result<()> {
        self.c.finish(resolve, world, files)?;

        let ctx = Ctx::new(resolve, world, &self.c, &self.opts);
        check_supported(&ctx)?;
        files.push(&ctx.lean_file(), lean_gen::generate(&ctx)?.as_bytes());
        let (bridge, certificate) = bridge::generate(&ctx)?;
        files.push(&ctx.bridge_file(), bridge.as_bytes());
        files.push(
            &format!("{}.abi.lean", self.c.world_name().to_snake_case()),
            certificate.as_bytes(),
        );
        Ok(())
    }
}
