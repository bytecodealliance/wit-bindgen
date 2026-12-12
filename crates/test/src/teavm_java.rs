use crate::{Compile, LanguageMethods, Runner, Verify};
use anyhow::{Context, Result, bail};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct TeavmJava;

pub struct State {
    classpath: String,
    driver_classes: PathBuf,
}

const TEAVM_VERSION: &str = "0.17.0";

const TEAVM_MAVEN_ARTIFACTS: &[(&str, &str, &str)] = &[
    ("org/teavm", "teavm-tooling", TEAVM_VERSION),
    ("org/teavm", "teavm-core", TEAVM_VERSION),
    ("org/teavm", "teavm-classlib", TEAVM_VERSION),
    ("org/teavm", "teavm-interop", TEAVM_VERSION),
    ("org/teavm", "teavm-jso", TEAVM_VERSION),
    ("org/teavm", "teavm-jso-apis", TEAVM_VERSION),
    ("org/teavm", "teavm-jso-impl", TEAVM_VERSION),
    ("org/teavm", "teavm-metaprogramming-api", TEAVM_VERSION),
    ("org/teavm", "teavm-metaprogramming-impl", TEAVM_VERSION),
    ("org/teavm", "teavm-platform", TEAVM_VERSION),
    ("org/teavm", "teavm-extension-apis", TEAVM_VERSION),
    ("org/teavm", "teavm-extension-spi", TEAVM_VERSION),
    ("org/teavm", "teavm-extension-spi-util", TEAVM_VERSION),
    ("org/teavm", "teavm-relocated-libs-asm", TEAVM_VERSION),
    (
        "org/teavm",
        "teavm-relocated-libs-asm-analysis",
        TEAVM_VERSION,
    ),
    (
        "org/teavm",
        "teavm-relocated-libs-asm-commons",
        TEAVM_VERSION,
    ),
    ("org/teavm", "teavm-relocated-libs-asm-tree", TEAVM_VERSION),
    ("org/teavm", "teavm-relocated-libs-asm-util", TEAVM_VERSION),
    ("org/teavm", "teavm-relocated-libs-hppc", TEAVM_VERSION),
    ("org/teavm", "teavm-relocated-libs-rhino", TEAVM_VERSION),
    ("commons-cli", "commons-cli", "1.11.0"),
    ("joda-time", "joda-time", "2.12.2"),
    ("com/jcraft", "jzlib", "1.1.3"),
];

const TEAVM_DRIVER_JAVA: &str = r#"
import java.io.File;
import java.net.URL;
import java.net.URLClassLoader;
import org.teavm.tooling.ConsoleTeaVMToolLog;
import org.teavm.tooling.TeaVMTargetType;
import org.teavm.tooling.TeaVMTool;
import org.teavm.vm.TeaVMOptimizationLevel;

public class TeaVMDriver {
    public static void main(String[] args) throws Exception {
        File classesDir = new File(args[0]);
        File outDir = new File(args[1]);
        String outFile = args[2];
        String mainClass = args[3];

        TeaVMTool tool = new TeaVMTool();
        tool.setTargetType(TeaVMTargetType.WEBASSEMBLY_GC);
        tool.setTargetDirectory(outDir);
        tool.setTargetFileName(outFile);
        tool.setMainClass(mainClass);
        tool.setOptimizationLevel(TeaVMOptimizationLevel.SIMPLE);
        tool.setDebugInformationGenerated(false);
        tool.setSourceMapsFileGenerated(false);
        tool.setLog(new ConsoleTeaVMToolLog(false));

        URLClassLoader cl = new URLClassLoader(
            new URL[] { classesDir.toURI().toURL() },
            TeaVMDriver.class.getClassLoader()
        );
        tool.setClassLoader(cl);

        for (int i = 4; i < args.length; i++) {
            tool.getClassesToPreserve().add(args[i]);
        }

        tool.generate();
        if (!tool.getProblemProvider().getSevereProblems().isEmpty()) {
            System.exit(1);
        }
    }
}
"#;

const TEAVM_ENTRY_POINT_JAVA: &str = r#"
public class TeaVmEntryPoint {
    public static void main(String[] args) {}
}
"#;

fn cp_sep() -> &'static str {
    if cfg!(windows) { ";" } else { ":" }
}

impl LanguageMethods for TeavmJava {
    fn display(&self) -> &str {
        "teavm-java"
    }

    fn comment_prefix_for_test_config(&self) -> Option<&str> {
        Some("//@")
    }

    fn default_bindgen_args_for_codegen(&self) -> &[&str] {
        &["--generate-stub"]
    }

    fn should_fail_verify(
        &self,
        _runner: &Runner,
        name: &str,
        config: &crate::config::WitConfig,
        _args: &[String],
    ) -> bool {
        (config.async_
            && !matches!(
                name,
                "simple-call-import.wit"
                    | "simple-pending-import.wit"
                    | "simple-yield.wit"
                    | "async-export-result.wit"
            ))
            || config.error_context
            // TODO: implement resource support, multiversion packages, and
            // world/type name disambiguation, then remove these exclusions:
            || matches!(
                name,
                "resources.wit"
                    | "resource-alias.wit"
                    | "return-resource-from-export.wit"
                    | "import-and-export-resource.wit"
                    | "import-and-export-resource-alias.wit"
                    | "resources-with-lists.wit"
                    | "resource-local-alias.wit"
                    | "resource-local-alias-borrow.wit"
                    | "resource-local-alias-borrow-import.wit"
                    | "resource-borrow-in-record.wit"
                    | "resource-borrow-in-record-export.wit"
                    | "resource-own-in-other-interface.wit"
                    | "resources-in-aggregates.wit"
                    | "resource-fallible-constructor.wit"
                    | "more-variants.wit"
                    | "issue668.wit"
                    | "issue929.wit"
                    | "issue929-no-import.wit"
                    | "issue929-no-export.wit"
                    | "issue929-only-methods.wit"
                    | "issue1466.wit"
                    | "issue1615-declaration-order.wit"
                    | "issue1642.wit"
                    | "issue1658.wit"
                    | "issue-1658.wit"
                    | "resource-record-cycle.wit"
                    | "issue1703.wit"
                    | "issue1731.wit"
                    | "same-names5.wit"
                    | "multiversion"
            )
    }

    fn prepare(&self, runner: &mut Runner) -> Result<()> {
        println!("Testing if Java toolchain exists...");
        runner
            .run_command(Command::new("javac").arg("-version"))
            .context("failed to find `javac`")?;
        runner
            .run_command(Command::new("java").arg("-version"))
            .context("failed to find `java`")?;

        let cwd = env::current_dir()?;
        let base_dir = cwd.join(&runner.opts.artifacts).join("teavm-java");

        let jars_dir = if let Ok(dir) = env::var("TEAVM_JARS_DIR") {
            PathBuf::from(dir)
        } else {
            let dir = base_dir.join("jars");
            fs::create_dir_all(&dir)?;
            for (group, artifact, version) in TEAVM_MAVEN_ARTIFACTS {
                let filename = format!("{artifact}-{version}.jar");
                let dst = dir.join(&filename);
                if !dst.exists() {
                    let url = format!(
                        "https://repo1.maven.org/maven2/{group}/{artifact}/{version}/{filename}"
                    );
                    println!("Downloading {url}...");
                    let tmp = dir.join(format!("{filename}.tmp"));
                    runner.run_command(
                        Command::new("curl")
                            .arg("-fsSL")
                            .arg("-o")
                            .arg(&tmp)
                            .arg(&url),
                    )?;
                    fs::rename(&tmp, &dst)?;
                }
            }
            dir
        };

        let mut jar_paths = Vec::new();
        for entry in fs::read_dir(&jars_dir)
            .with_context(|| format!("failed to read TeaVM jars dir {jars_dir:?}"))?
        {
            let path = entry?.path();
            if path.extension().and_then(|s| s.to_str()) == Some("jar") {
                jar_paths.push(path.to_string_lossy().into_owned());
            }
        }
        jar_paths.sort();
        if jar_paths.is_empty() {
            bail!("no .jar files found in {jars_dir:?}");
        }
        let classpath = jar_paths.join(cp_sep());

        let driver_src = base_dir.join("TeaVMDriver.java");
        let driver_classes = base_dir.join("driver_classes");
        fs::create_dir_all(&driver_classes)?;
        let changed = super::write_if_different(&driver_src, TEAVM_DRIVER_JAVA)?;
        if changed || !driver_classes.join("TeaVMDriver.class").exists() {
            runner.run_command(
                Command::new("javac")
                    .arg("-cp")
                    .arg(&classpath)
                    .arg("-d")
                    .arg(&driver_classes)
                    .arg(&driver_src),
            )?;
        }

        runner.teavm_java_state = Some(State {
            classpath,
            driver_classes,
        });
        Ok(())
    }

    fn verify(&self, runner: &Runner, verify: &Verify<'_>) -> Result<()> {
        let state = runner.teavm_java_state.as_ref().unwrap();
        let java_files = collect_java_files(verify.bindings_dir)?;
        if java_files.is_empty() {
            return Ok(());
        }
        let classes_dir = verify.artifacts_dir.join("classes");
        fs::create_dir_all(&classes_dir)?;

        let mut cmd = Command::new("javac");
        cmd.arg("-cp")
            .arg(&state.classpath)
            .arg("-d")
            .arg(&classes_dir);
        for file in &java_files {
            cmd.arg(file);
        }
        runner.run_command(&mut cmd)?;
        Ok(())
    }

    fn compile(&self, runner: &Runner, compile: &Compile<'_>) -> Result<()> {
        let state = runner.teavm_java_state.as_ref().unwrap();

        // Place user source classes from `runner.java` / `test.java` into their
        // matching package directories under `bindings_dir`.
        write_java_source_units(&compile.component.contents, compile.bindings_dir)?;

        // Add TeaVM entry-point class.
        let entry_src = compile.bindings_dir.join("TeaVmEntryPoint.java");
        fs::write(&entry_src, TEAVM_ENTRY_POINT_JAVA)?;

        let java_files = collect_java_files(compile.bindings_dir)?;
        let classes_dir = compile.artifacts_dir.join("classes");
        fs::create_dir_all(&classes_dir)?;

        let mut javac = Command::new("javac");
        javac
            .arg("-cp")
            .arg(&state.classpath)
            .arg("-d")
            .arg(&classes_dir);
        for file in &java_files {
            javac.arg(file);
        }
        runner.run_command(&mut javac)?;

        // Compile bytecode to stock TeaVM wasm-gc core module.
        let wasm_dir = compile.artifacts_dir.join("wasm");
        fs::create_dir_all(&wasm_dir)?;

        let driver_cp = format!(
            "{}{}{}",
            state.driver_classes.display(),
            cp_sep(),
            state.classpath
        );
        let mut teavm = Command::new("java");
        teavm
            .arg("-cp")
            .arg(&driver_cp)
            .arg("TeaVMDriver")
            .arg(&classes_dir)
            .arg(&wasm_dir)
            .arg("classes.wasm")
            .arg("TeaVmEntryPoint");

        for file in &java_files {
            if file == &entry_src {
                continue;
            }
            let rel = file.strip_prefix(compile.bindings_dir)?;
            let class_name = rel
                .to_str()
                .context("non-utf8 java path")?
                .strip_suffix(".java")
                .context("expected .java suffix")?
                .replace(std::path::MAIN_SEPARATOR, ".")
                .replace('/', ".");
            teavm.arg(class_name);
        }
        runner.run_command(&mut teavm)?;

        // Rewrite stock TeaVM wasm-gc core module into a standalone core module.
        let raw_wasm_path = wasm_dir.join("classes.wasm");
        let raw_wasm = fs::read(&raw_wasm_path)
            .with_context(|| format!("failed to read {raw_wasm_path:?}"))?;
        let standalone_wasm = wit_bindgen_teavm_java::wasm_shim::standalone_teavm_wasm(&raw_wasm)
            .context("failed to post-process stock TeaVM wasm-gc module")?;

        let core_wasm = compile.output.with_extension("core.wasm");
        fs::write(&core_wasm, standalone_wasm)?;

        runner
            .convert_core_module_to_component(&core_wasm, compile)
            .with_context(|| format!("failed to convert {core_wasm:?}"))?;

        Ok(())
    }
}

fn collect_java_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    collect_java_files_rec(dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn collect_java_files_rec(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_java_files_rec(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("java") {
            out.push(path);
        }
    }
    Ok(())
}

/// Splits a `.java` test file into one or more Java compilation units whenever
/// a top-level `package <pkg>;` line begins a new unit, writing each unit to
/// `<bindings_dir>/<pkg_path>/<ClassName>.java`.
fn write_java_source_units(contents: &str, bindings_dir: &Path) -> Result<()> {
    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();

    for line in contents.lines() {
        if line.starts_with("//@") {
            continue;
        }
        if line.starts_with("package ") && !current.trim().is_empty() {
            chunks.push(std::mem::take(&mut current));
        }
        current.push_str(line);
        current.push('\n');
    }
    if !current.trim().is_empty() {
        chunks.push(current);
    }

    for chunk in chunks {
        let pkg = chunk
            .lines()
            .find_map(|l| {
                let l = l.trim();
                l.strip_prefix("package ")
                    .and_then(|rest| rest.strip_suffix(';'))
                    .map(str::trim)
            })
            .context("expected `package <pkg>;` declaration in Java test source")?;

        let class_name = chunk
            .lines()
            .find_map(|l| {
                let l = l.trim();
                let after = l
                    .strip_prefix("public class ")
                    .or_else(|| l.strip_prefix("public final class "))
                    .or_else(|| l.strip_prefix("public abstract class "))
                    .or_else(|| l.strip_prefix("class "))?;
                after
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '$')
                    .next()
                    .filter(|s| !s.is_empty())
            })
            .context("expected class declaration in Java test source")?;

        let mut dir = bindings_dir.to_path_buf();
        for segment in pkg.split('.') {
            dir.push(segment);
        }
        fs::create_dir_all(&dir)?;
        fs::write(dir.join(format!("{class_name}.java")), chunk)?;
    }

    Ok(())
}
