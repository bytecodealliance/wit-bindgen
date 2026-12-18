use crate::{Bindgen, Compile, LanguageMethods, Runner, Verify};
use anyhow::{Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Lean 4 guest bindings.
///
/// Verification checks that the generated Lean module elaborates and that the
/// generated C bridge compiles against the headers of the installed Lean
/// toolchain, using wasi-sdk when configured and the host C compiler otherwise.
/// It is skipped when `lean` is not installed. Building runnable
/// components needs a wasm build of the Lean runtime: build the vcpkg port in
/// `crates/lean/tests/vcpkg`, which is found automatically, set
/// `WASI_SDK_PATH` to wasi-sdk and optionally `WASM_OPT` to Binaryen's
/// `wasm-opt`, which converts the exception handling to the format Wasmtime
/// accepts. Without a runtime compilation is expected to fail.
pub struct Lean;

/// Marker file written when the generator reports a WIT feature it does not
/// support yet, which skips verification of that test.
const SKIPPED: &str = "SKIPPED";

fn lean_prefix() -> Option<PathBuf> {
    let out = Command::new("lean").arg("--print-prefix").output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(PathBuf::from(String::from_utf8(out.stdout).ok()?.trim()))
}

fn find_files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_files(&path, ext, out);
        } else if path.extension().is_some_and(|e| e == ext) {
            out.push(path);
        }
    }
}

impl LanguageMethods for Lean {
    fn display(&self) -> &str {
        "lean"
    }

    fn comment_prefix_for_test_config(&self) -> Option<&str> {
        Some("--@")
    }

    fn should_fail_verify(
        &self,
        _runner: &Runner,
        _name: &str,
        _config: &crate::config::WitConfig,
        _args: &[String],
    ) -> bool {
        false
    }

    fn generate_bindings(&self, runner: &Runner, bindgen: &Bindgen, dir: &Path) -> Result<()> {
        let mut cmd = Command::new(&runner.wit_bindgen);
        cmd.arg("lean")
            .arg(&bindgen.wit_path)
            .arg("--world")
            .arg(format!("%{}", bindgen.world))
            .arg("--out-dir")
            .arg(dir)
            .args(&bindgen.args);
        match runner.run_command(&mut cmd) {
            Ok(_) => Ok(()),
            Err(e) => {
                let msg = format!("{e:?}");
                if msg.contains("not supported by the Lean generator")
                    || msg.contains("the Lean generator does not support")
                    || msg.contains("not yet implemented")
                {
                    fs::create_dir_all(dir)?;
                    fs::write(dir.join(SKIPPED), msg)?;
                    Ok(())
                } else {
                    Err(e)
                }
            }
        }
    }

    fn prepare(&self, _runner: &mut Runner) -> Result<()> {
        Ok(())
    }

    fn compile(&self, runner: &Runner, compile: &Compile<'_>) -> Result<()> {
        let Some(runtime) = wasm_runtime(&runner.opts.c.c_target) else {
            bail!(
                "building Lean components requires the `lean4-wasi` vcpkg install, see crates/lean/tests/vcpkg/README.md"
            )
        };
        build_component(runner, compile, &runtime)
    }

    fn should_fail_compile(
        &self,
        runner: &Runner,
        _path: &Path,
        _config: &crate::config::WitConfig,
    ) -> bool {
        wasm_runtime(&runner.opts.c.c_target).is_none()
    }

    fn verify(&self, runner: &Runner, verify: &Verify<'_>) -> Result<()> {
        if verify.bindings_dir.join(SKIPPED).exists() {
            return Ok(());
        }
        let Some(prefix) = lean_prefix() else {
            eprintln!("skipping Lean verification: `lean` not found");
            return Ok(());
        };
        let lib = prefix.join("lib/lean");

        let mut leans = Vec::new();
        find_files(verify.bindings_dir, "lean", &mut leans);
        for lean in leans {
            let mut cmd = Command::new("lean");
            if lean.to_string_lossy().ends_with(".abi.lean") {
                cmd.arg("-DwarningAsError=true");
            }
            cmd.env("LEAN_PATH", &lib).arg(&lean);
            runner.run_command(&mut cmd)?;
        }

        let mut cs = Vec::new();
        find_files(verify.bindings_dir, "c", &mut cs);
        for c in cs {
            let mut cmd = if let Some(sdk) = &runner.opts.c.wasi_sdk_path {
                let mut cmd = Command::new(sdk.join("bin/clang"));
                cmd.arg(format!("--target={}", runner.opts.c.c_target));
                cmd
            } else {
                if cfg!(windows) {
                    bail!("`WASI_SDK_PATH` is required to verify Lean C bindings on Windows");
                }
                Command::new("cc")
            };
            cmd.arg("-fsyntax-only")
                .arg("-Wall")
                .arg("-I")
                .arg(prefix.join("include"))
                .arg("-I")
                .arg(verify.bindings_dir)
                .arg(&c);
            runner.run_command(&mut cmd)?;
        }
        Ok(())
    }
}

/// The install of the `lean4-wasi` vcpkg port in `crates/lean/tests/vcpkg`
/// (see its README), when it has been built.
fn wasm_runtime(target: &str) -> Option<PathBuf> {
    let installed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../lean/tests/vcpkg/vcpkg_installed")
        .join(target);
    installed
        .join("lib/libleanrt.a")
        .exists()
        .then_some(installed)
}

/// Compiles the Lean test source, together with the generated bindings and
/// bridge, against the wasm Lean runtime into a component.
fn build_component(runner: &Runner, compile: &Compile<'_>, runtime: &Path) -> Result<()> {
    let Some(prefix) = lean_prefix() else {
        bail!("`lean` not found");
    };
    let Some(sdk) = runner.opts.c.wasi_sdk_path.clone() else {
        bail!("`WASI_SDK_PATH` is required to build Lean components");
    };
    let lean_lib = prefix.join("lib/lean");
    let work = compile.output.with_extension("lean-build");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(work.join("lib"))?;
    let world = &compile.component.bindgen.world;
    let triple = &runner.opts.c.c_target;
    // wasm32-wasip3 builds use the sysroot with cooperative threads.
    let sysroot = triple
        .contains("wasip3")
        .then(|| sdk.join("share/wasi-sysroot/experimental-coop-threads"));
    let sdk_clang = |cxx: bool| {
        let mut cmd = Command::new(sdk.join(if cxx { "bin/clang++" } else { "bin/clang" }));
        cmd.arg(format!("--target={triple}"));
        if let Some(sysroot) = &sysroot {
            cmd.arg(format!("--sysroot={}", sysroot.display()));
        }
        cmd
    };

    // The bindings module, then the test source as the `Main` module.
    let mut objects = Vec::new();
    let mut c_files = Vec::new();
    let mut leans = Vec::new();
    find_files(compile.bindings_dir, "lean", &mut leans);
    for lean in leans {
        if lean.to_string_lossy().ends_with(".abi.lean") {
            let mut cmd = Command::new("lean");
            cmd.arg("-DwarningAsError=true").arg(&lean);
            runner.run_command(&mut cmd)?;
            continue;
        }
        let stem = lean.file_stem().unwrap().to_string_lossy().into_owned();
        let lib = work.join("lib");
        fs::copy(&lean, lib.join(format!("{stem}.lean")))?;
        // Run from the directory so that the module is named `{stem}`.
        let mut cmd = Command::new("lean");
        cmd.current_dir(&lib)
            .env("LEAN_PATH", &lean_lib)
            .arg("-o")
            .arg(format!("{stem}.olean"))
            .arg("-c")
            .arg(format!("{stem}.c"))
            .arg(format!("{stem}.lean"));
        runner.run_command(&mut cmd)?;
        let c = lib.join(format!("{stem}.c"));
        c_files.push((c, false));
    }
    let main_lean = work.join("Main.lean");
    fs::copy(&compile.component.path, &main_lean)?;
    let main_c = work.join("Main.c");
    // Run from the directory so that the module is named `Main`.
    let mut cmd = Command::new("lean");
    cmd.current_dir(&work)
        .env(
            "LEAN_PATH",
            std::env::join_paths([&lean_lib, &work.join("lib")])?,
        )
        .arg("-c")
        .arg("Main.c")
        .arg("Main.lean");
    runner.run_command(&mut cmd)?;
    c_files.push((main_c, true));
    // The bindings C file and the bridge.
    let snake = heck::ToSnakeCase::to_snake_case(world.as_str());
    c_files.push((compile.bindings_dir.join(format!("{snake}.c")), false));
    c_files.push((compile.bindings_dir.join(format!("{snake}_lean.c")), false));

    for (i, (c, is_main)) in c_files.iter().enumerate() {
        let object = work.join(format!("{i}.o"));
        let mut cmd = sdk_clang(false);
        cmd.arg("-Os")
            .arg("-I")
            .arg(runtime.join("include"))
            .arg("-I")
            .arg(compile.bindings_dir);
        if *is_main {
            cmd.arg("-Dmain=unused_main");
        }
        cmd.arg("-c").arg(c).arg("-o").arg(&object);
        runner.run_command(&mut cmd)?;
        objects.push(object);
    }

    let core = work.join("core.wasm");
    let mut cmd = sdk_clang(true);
    cmd.arg("-fwasm-exceptions")
        .arg("-mexec-model=reactor")
        .arg("-Wl,--gc-sections")
        // Keep a core module so that `wasm-opt` can run before componentizing.
        .arg("-Wl,--skip-wit-component")
        .arg("-Wl,-z,stack-size=8388608")
        .arg(format!(
            "-L{}",
            sdk.join("share/wasi-sysroot/lib")
                .join(triple)
                .join("eh")
                .display()
        ))
        .args(&objects)
        .arg(
            compile
                .bindings_dir
                .join(format!("{snake}_component_type.o")),
        )
        .arg(runtime.join("lib/libleanStd.a"))
        .arg(runtime.join("lib/libleanInit.a"))
        .arg(runtime.join("lib/libleanrt.a"))
        .arg("-lunwind")
        .arg("-o")
        .arg(&core);
    runner.run_command(&mut cmd)?;

    let wasm_opt = std::env::var_os("WASM_OPT").unwrap_or_else(|| "wasm-opt".into());
    let translated = work.join("core-exnref.wasm");
    let mut cmd = Command::new(wasm_opt);
    cmd.arg(&core)
        .arg("--enable-exception-handling")
        .arg("--translate-to-exnref")
        .arg("-o")
        .arg(&translated);
    runner.run_command(&mut cmd)?;

    runner.convert_core_module_to_component(&translated, compile)
}
