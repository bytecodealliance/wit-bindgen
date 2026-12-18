use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::Path;
use std::process::Command;
use test_helpers::{run_command, test_directory};
use wit_bindgen_core::{Files, wit_parser::Resolve};

fn generate(wit: &str, world: &str) -> Result<Files> {
    let mut resolve = Resolve::default();
    let package = resolve.push_str("test.wit", wit)?;
    let world = resolve.select_world(&[package], Some(world))?;
    let mut files = Files::default();
    wit_bindgen_lean::Opts::default()
        .build()
        .generate(&mut resolve, world, &mut files)?;
    Ok(files)
}

fn write_files(dir: &Path, files: &Files) -> Result<()> {
    fs::create_dir_all(dir)?;
    for (name, contents) in files.iter() {
        fs::write(dir.join(name), contents)?;
    }
    Ok(())
}

fn fixture(dir: &Path) -> Result<()> {
    write_files(
        dir,
        &generate(
            include_str!("../../../tests/runtime/lean-abi/test.wit"),
            "test",
        )?,
    )
}

fn spill_wit(objects: usize) -> String {
    let fields = (0..objects)
        .map(|i| format!("field{i}: string"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "package test:spill; interface i {{ record huge {{ {fields} }} \
         f: func(x: huge); }} world w {{ export i; }}"
    )
}

fn cases(prefix: &str, count: usize, payload: impl Fn(usize) -> bool) -> String {
    (0..count)
        .map(|i| {
            if payload(i) {
                format!("{prefix}{i}(u8)")
            } else {
                format!("{prefix}{i}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Representation boundaries: enum and flags widths, Lean's tag and scalar
/// limits, and every primitive.
fn widths_wit() -> String {
    let none = |_| false;
    let flags = |n| cases("a", n, none);
    format!(
        "package test:widths; interface widths {{\n\
         flags f8 {{ {} }} flags f9 {{ {} }} flags f17 {{ {} }}\n\
         enum one {{ only }} enum two {{ yes, no }}\n\
         enum e255 {{ {} }} enum e256 {{ {} }}\n\
         variant nullary {{ {} }}\n\
         variant mixed {{ {} }}\n\
         record layout {{ wide: e256, small: u8, f: f9, s: s16, ch: char, ok: bool }}\n\
         roundtrip-one: func(x: one) -> one; roundtrip-two: func(x: two) -> two;\n\
         roundtrip-e255: func(x: e255) -> e255; roundtrip-e256: func(x: e256) -> e256;\n\
         roundtrip-nullary: func(x: nullary) -> nullary;\n\
         roundtrip-mixed: func(x: mixed) -> mixed;\n\
         roundtrip-f8: func(x: f8) -> f8; roundtrip-f9: func(x: f9) -> f9;\n\
         roundtrip-f17: func(x: f17) -> f17;\n\
         roundtrip-layout: func(x: layout) -> layout;\n\
         scalars: func(a: bool, b: s8, c: s16, d: s32, e: s64, f: char, g: f32, h: f64) -> char;\n\
         }} world probe {{ export widths; import widths; }}",
        flags(8),
        flags(9),
        flags(17),
        cases("c", 255, none),
        cases("c", 256, none),
        cases("c", 256, none),
        cases("c", 256, |i| i == 243),
    )
}

fn expect_failure(cmd: &mut Command, diagnostic: &str) -> Result<()> {
    let output = cmd
        .output()
        .with_context(|| format!("failed to execute {cmd:?}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    ensure!(
        !output.status.success() && (stdout.contains(diagnostic) || stderr.contains(diagnostic)),
        "expected failure containing {diagnostic:?}\ncommand: {cmd:?}\n\
         status: {}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        output.status,
    );
    Ok(())
}

fn reject_certificate(certificate: &Path, source: &str) -> Result<()> {
    fs::write(certificate, source)?;
    expect_failure(
        Command::new("lean")
            .arg("-DwarningAsError=true")
            .arg(certificate),
        "decide",
    )
}

#[test]
fn constructor_spill_limit() -> Result<()> {
    generate(&spill_wit(255), "w")?;
    let error = generate(&spill_wit(256), "w")
        .err()
        .context("constructor spill was not rejected")?;
    ensure!(
        format!("{error:#}").contains("maximum 255"),
        "unexpected constructor spill error: {error:#}"
    );
    Ok(())
}

#[test]
fn constructor_tag_limit() -> Result<()> {
    let wit = |payload| {
        format!(
            "package test:tags; interface i {{ variant v {{ {} }} f: func(x: v); }} \
             world w {{ export i; }}",
            cases("c", 256, |i| i == payload)
        )
    };
    generate(&wit(243), "w")?;
    let error = generate(&wit(244), "w")
        .err()
        .context("payload constructor tag 244 was not rejected")?;
    ensure!(
        format!("{error:#}").contains("first 244 cases"),
        "unexpected constructor tag error: {error:#}"
    );
    Ok(())
}

#[test]
fn constructor_scalar_limit() -> Result<()> {
    let wit = |extra: &str| {
        let fields = (0..127)
            .map(|i| format!("x{i}: u64"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "package test:scalars; interface i {{ record r {{ {fields}, \
             g0: u32, g1: u16, g2: u8{extra} }} f: func(x: r); }} world w {{ export i; }}"
        )
    };
    generate(&wit(""), "w")?;
    let error = generate(&wit(", g3: u8"), "w")
        .err()
        .context("1024 scalar bytes were not rejected")?;
    ensure!(
        format!("{error:#}").contains("at most 1023"),
        "unexpected scalar limit error: {error:#}"
    );
    Ok(())
}

#[test]
#[ignore = "requires Lean 4.36 or newer"]
fn certificates() -> Result<()> {
    let work = test_directory("abi", "lean", "certificates");
    let out = work.join("out");
    fixture(&out)?;
    let certificate = out.join("test.abi.lean");
    run_command(
        Command::new("lean")
            .arg("-DwarningAsError=true")
            .arg(&certificate),
    );
    let source = fs::read_to_string(&certificate)?;
    for field in ["offsets", "inverse", "accessors"] {
        let (head, rest) = source
            .split_once(&format!("{field} := "))
            .with_context(|| format!("no {field} certificate to corrupt"))?;
        let (table, rest) = rest.split_once('[').context("no field table")?;
        let prefix = format!("{head}{field} := {table}[");
        let (entries, after) = rest.split_once(']').context("unterminated field table")?;
        let mut values = entries.split(',').map(str::trim).collect::<Vec<_>>();
        if field == "accessors" {
            *values
                .iter_mut()
                .find(|value| **value == ".u64")
                .context("no u64 accessor to corrupt")? = ".u32";
        } else {
            *values.last_mut().context("empty field table")? = "0";
        }
        let corrupted = format!("{prefix}{}]{after}", values.join(", "));
        reject_certificate(&certificate, &corrupted)
            .with_context(|| format!("corrupt {field} was not rejected"))?;
    }
    let corrupted = source.replacen("storage := .bytes", "storage := .objects", 1);
    ensure!(
        corrupted != source,
        "no byte-array storage certificate to corrupt"
    );
    reject_certificate(&certificate, &corrupted)
        .context("corrupt sequence storage was not rejected")?;
    fs::write(&certificate, source)?;

    let widths = work.join("widths");
    write_files(&widths, &generate(&widths_wit(), "probe")?)?;
    let certificate = widths.join("probe.abi.lean");
    let source = fs::read_to_string(&certificate)?;
    for (what, from, to) in [
        ("primitive", "(.s16, .u16)", "(.s16, .u8)"),
        ("enum width", "⟨256, [], .u16, .u8⟩", "⟨256, [], .u8, .u8⟩"),
        (
            "payload tag",
            "⟨256, [], .u16, .u8⟩",
            "⟨256, [244], .obj, .u8⟩",
        ),
        ("flags width", "⟨17, .u32, .u32⟩", "⟨17, .u16, .u32⟩"),
    ] {
        let corrupted = source.replacen(from, to, 1);
        ensure!(corrupted != source, "no {what} certificate to corrupt");
        reject_certificate(&certificate, &corrupted)
            .with_context(|| format!("corrupt {what} was not rejected"))?;
    }
    fs::write(&certificate, source)?;
    run_command(
        Command::new("lean")
            .arg("-DwarningAsError=true")
            .arg(&certificate),
    );

    let fields = (0..1023)
        .map(|i| format!("b{i}: u8"))
        .collect::<Vec<_>>()
        .join(", ");
    let bytes_wit = format!(
        "package test:bytes; interface i {{ record r {{ {fields} }} f: func(x: r); }} \
         world w {{ export i; }}"
    );
    for (name, wit) in [("spill", spill_wit(255)), ("bytes", bytes_wit)] {
        let dir = work.join(name);
        write_files(&dir, &generate(&wit, "w")?)?;
        run_command(
            Command::new("lean")
                .arg("-DwarningAsError=true")
                .arg(dir.join("w.abi.lean")),
        );
    }
    Ok(())
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[test]
#[ignore = "requires Lean 4.36 or newer and a native C compiler"]
fn native_conformance() -> Result<()> {
    let work = test_directory("abi", "lean", "native");
    let out = work.join("out");
    fixture(&out)?;
    let prefix = Command::new("lean").arg("--print-prefix").output()?;
    ensure!(
        prefix.status.success(),
        "lean --print-prefix failed: {}",
        String::from_utf8_lossy(&prefix.stderr)
    );
    let prefix = std::path::PathBuf::from(std::str::from_utf8(&prefix.stdout)?.trim());
    run_command(
        Command::new("lean")
            .args(["-o", "Test.olean", "-c", "Test.c", "Test.lean"])
            .current_dir(&out),
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::copy(
        root.join("tests/runtime/lean-abi/test.lean"),
        work.join("Main.lean"),
    )?;
    run_command(
        Command::new("lean")
            .args(["-c", "Main.c", "Main.lean"])
            .current_dir(&work)
            .env(
                "LEAN_PATH",
                std::env::join_paths([prefix.join("lib/lean"), out.clone()])?,
            ),
    );
    let compile = |bridge: &Path, probe: &Path| {
        run_command(
            Command::new("cc")
                // Avoid ELF copy relocations for data imported from Lean's shared runtime.
                .arg("-fPIC")
                .arg("-I")
                .arg(prefix.join("include"))
                .arg("-I")
                .arg(&out)
                .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/abi/native.c"))
                .arg(bridge)
                .arg(out.join("test.c"))
                .arg(out.join("Test.c"))
                .arg(work.join("Main.c"))
                .arg("-L")
                .arg(prefix.join("lib/lean"))
                .arg("-lleanshared")
                .arg(format!("-Wl,-rpath,{}", prefix.join("lib/lean").display()))
                .arg("-o")
                .arg(probe),
        );
    };
    let bridge = out.join("test_lean.c");
    let probe = work.join("probe");
    compile(&bridge, &probe);
    run_command(Command::new(&probe).current_dir(&work));

    let original = fs::read_to_string(&bridge)?;
    let corrupted = original.replacen("lean_ctor_get_uint64(", "lean_ctor_get_uint32(", 1);
    ensure!(
        corrupted != original,
        "no scalar load in emitted C to corrupt"
    );
    let bad_bridge = work.join("corrupt.c");
    fs::write(&bad_bridge, corrupted)?;
    let bad_probe = work.join("probe-corrupt");
    compile(&bad_bridge, &bad_probe);
    expect_failure(
        Command::new(&bad_probe).current_dir(&work),
        "expected_check_mixed",
    )
}

/// Checks the bridge's C prototypes against those Lean's compiler emits for
/// the same declarations, so representation choices are not self-certified.
#[cfg(unix)]
#[test]
#[ignore = "requires Lean 4.36 or newer and a native C compiler"]
fn lean_prototypes() -> Result<()> {
    let work = test_directory("abi", "lean", "prototypes");
    write_files(&work, &generate(&widths_wit(), "probe")?)?;
    let prefix = Command::new("lean").arg("--print-prefix").output()?;
    ensure!(prefix.status.success(), "lean --print-prefix failed");
    let prefix = std::path::PathBuf::from(std::str::from_utf8(&prefix.stdout)?.trim());
    run_command(
        Command::new("lean")
            .args(["-o", "Probe.olean", "-c", "Probe.c", "Probe.lean"])
            .current_dir(&work),
    );

    // Lean emits export prototypes only for definitions, so implement each
    // `Export` signature with a stub of the right arity.
    let bindings = fs::read_to_string(work.join("Probe.lean"))?;
    let mut impl_lean = String::from("import Probe\n");
    for line in bindings.lines() {
        let Some((symbol, signature)) = line
            .split_once("@[export ")
            .and_then(|(_, rest)| rest.split_once("] def impl : "))
        else {
            continue;
        };
        let signature = signature.split_whitespace().next().unwrap_or_default();
        let arity = bindings
            .lines()
            .find_map(|l| l.strip_prefix(&format!("abbrev {signature} := ")))
            .with_context(|| format!("no signature for {signature}"))?
            .matches('→')
            .count();
        impl_lean.push_str(&format!(
            "@[export {symbol}] def {} : {signature} := fun{} => pure default\n",
            symbol,
            " _".repeat(arity)
        ));
    }
    fs::write(work.join("Impl.lean"), impl_lean)?;
    run_command(
        Command::new("lean")
            .args(["-c", "Impl.c", "Impl.lean"])
            .current_dir(&work)
            .env(
                "LEAN_PATH",
                std::env::join_paths([prefix.join("lib/lean"), work.clone()])?,
            ),
    );

    let mut prototypes = String::new();
    let mut count = 0;
    for file in ["Probe.c", "Impl.c"] {
        for line in fs::read_to_string(work.join(file))?.lines() {
            let declaration = line.strip_prefix("LEAN_EXPORT ").unwrap_or(line);
            if line.ends_with(");")
                && !line.contains(" = ")
                && (declaration.contains(" lean_exports_")
                    || declaration.contains(" lean_wit_import_"))
            {
                prototypes.push_str(line);
                prototypes.push('\n');
                count += 1;
            }
        }
    }
    // Eleven functions, each both imported and exported.
    ensure!(count == 22, "found {count} Lean prototypes:\n{prototypes}");
    fs::write(work.join("prototypes.h"), prototypes)?;
    let check = |bridge: &Path| {
        let mut cmd = Command::new("cc");
        cmd.arg("-fsyntax-only")
            .arg("-I")
            .arg(prefix.join("include"))
            .arg("-I")
            .arg(&work)
            .args(["-include", "lean/lean.h", "-include"])
            .arg(work.join("prototypes.h"))
            .arg(bridge);
        cmd
    };
    let bridge = work.join("probe_lean.c");
    run_command(&mut check(&bridge));

    // A bridge using the old `u8` rule for 256-case enums must not compile.
    let original = fs::read_to_string(&bridge)?;
    let corrupted = original.replacen(
        "uint16_t lean_exports_test_widths_widths_roundtrip_e256(uint16_t",
        "uint8_t lean_exports_test_widths_widths_roundtrip_e256(uint8_t",
        1,
    );
    ensure!(corrupted != original, "no e256 export prototype to corrupt");
    let bad = work.join("corrupt.c");
    fs::write(&bad, corrupted)?;
    expect_failure(&mut check(&bad), "conflicting types")
}
