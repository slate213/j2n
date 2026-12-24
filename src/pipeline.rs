use crate::bytecode::{decode, Insn, InsnKind};
use crate::classfile::{
    build_loader_class, parse_code_attr, ClassFile, CodeInfo, Member, ACC_ABSTRACT,
    ACC_INTERFACE, ACC_NATIVE, ACC_PRIVATE, ACC_STATIC, ACC_SYNTHETIC,
};
use crate::descriptor::{hidden_descriptor, parse_method_descriptor};
use crate::filter::MethodFilter;
use crate::runtime_rs::RUNTIME;
use crate::translate::{translate_constructor_body, translate_helper_body, translate_method};
use std::collections::HashSet;
use std::env;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const LOADER_CLASS: &[u8] = include_bytes!("../assets/loader/dev/j2n/Loader.class");
const LOADER_PLAIN_CLASS: &[u8] =
    include_bytes!("../assets/loader-plain/dev/j2n/Loader.class");

#[derive(Clone, Debug)]
pub struct Options {
    pub jar: PathBuf,
    pub output: PathBuf,
    pub whitelist: Option<PathBuf>,
    pub blacklist: Option<PathBuf>,
    pub annotations: bool,
    pub custom_lib_dir: Option<String>,
    pub plain_lib_name: Option<String>,
    pub keep_sources: bool,
    pub rustc: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct RunResult {
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub output_jar: PathBuf,
    pub native_lib: Option<PathBuf>,
    pub converted_methods: usize,
    pub converted_classes: usize,
    pub skipped_methods: usize,
}

struct ClassOutcome {
    changed: bool,
    converted: usize,
    skipped: usize,
}

fn strip_entry(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    if upper.starts_with("META-INF/") {
        if upper.ends_with(".SF")
            || upper.ends_with(".DSA")
            || upper.ends_with(".RSA")
            || upper.ends_with(".EC")
            || upper.starts_with("META-INF/SIG-")
            || upper == "META-INF/INDEX.LIST"
        {
            return true;
        }
    }
    matches!(
        name,
        "dev/j2n/Loader.class" | "dev/j2n/Hidden.class" | "dev/j2n/loader.properties"
    )
}

fn constructor_split_pc(
    cf: &ClassFile,
    code: &CodeInfo,
    insns: &[Insn],
) -> Result<usize, String> {
    if insns.is_empty() || insns[0].op != 0x2a {
        return Err("constructor does not start with aload_0".to_string());
    }
    if cf.super_class == 0 {
        return Err("class has no superclass".to_string());
    }
    let super_name = cf.cp_class_name(cf.super_class)?.to_vec();
    let class_name = cf.class_name()?.to_vec();
    let mut target = None;
    for (i, insn) in insns.iter().enumerate() {
        if insn.op == 0xbb {
            return Err("new before super call".to_string());
        }
        if matches!(insn.op, 0xa8 | 0xa9 | 0xac..=0xb1 | 0xbf | 0xc9) {
            return Err("control flow before super call".to_string());
        }
        if matches!(insn.op, 0x36..=0x4e | 0x84) {
            return Err("local store before super call".to_string());
        }
        if insn.op == 0xb7 {
            if let InsnKind::U16(idx) = insn.kind {
                let (owner, name, _) = cf.resolve_member_ref(idx)?;
                if name == b"<init>"
                    && (owner == super_name.as_slice() || owner == class_name.as_slice())
                {
                    target = Some(i);
                    break;
                }
            }
        }
    }
    let ti = target.ok_or_else(|| "super constructor call not found".to_string())?;
    if ti + 1 >= insns.len() {
        return Err("constructor ends at super call".to_string());
    }
    let split = insns[ti + 1].pc;
    for insn in &insns[..=ti] {
        match &insn.kind {
            InsnKind::Branch { target } if *target >= split => {
                return Err("branch crosses super call".to_string());
            }
            InsnKind::TableSwitch {
                default, targets, ..
            } if *default >= split || targets.iter().any(|t| *t >= split) => {
                return Err("switch crosses super call".to_string());
            }
            InsnKind::LookupSwitch { default, pairs } if *default >= split
                || pairs.iter().any(|(_, t)| *t >= split) =>
            {
                return Err("switch crosses super call".to_string());
            }
            _ => {}
        }
    }
    if code
        .exceptions
        .iter()
        .any(|e| (e.start_pc as usize) < split || (e.handler_pc as usize) < split)
    {
        return Err("exception handler crosses super call".to_string());
    }
    Ok(split)
}

fn unique_helper_name(cf: &ClassFile, base: &str) -> Result<String, String> {
    let mut name = base.to_string();
    let mut i = 0usize;
    loop {
        let mut taken = false;
        for method in &cf.methods {
            if cf.member_name(method)? == name.as_bytes() {
                taken = true;
                break;
            }
        }
        if !taken {
            return Ok(name);
        }
        i += 1;
        name = format!("{}{}", base, i);
    }
}

fn add_native_helper(cf: &mut ClassFile, name: &str, desc: &[u8]) {
    let name_index = cf.add_utf8(name.as_bytes());
    let descriptor_index = cf.add_utf8(desc);
    cf.methods.push(Member {
        access_flags: ACC_PRIVATE | ACC_STATIC | ACC_NATIVE | ACC_SYNTHETIC,
        name_index,
        descriptor_index,
        attributes: Vec::new(),
    });
}

fn constructor_bridge_code(
    cf: &mut ClassFile,
    original_code: &CodeInfo,
    split_pc: usize,
    helper_name: &str,
    original_desc: &[u8],
    class_name: &[u8],
) -> Result<(Vec<u8>, u16, u16), String> {
    if split_pc > original_code.code.len() {
        return Err("constructor split is outside code".to_string());
    }
    let md = parse_method_descriptor(original_desc)?;
    let helper_desc = hidden_descriptor(class_name, original_desc, false)?;
    let helper_ref = cf.add_methodref(class_name, helper_name.as_bytes(), &helper_desc);
    let mut code = original_code.code[..split_pc].to_vec();
    code.push(0x2a);
    let mut slot = 1usize;
    for p in &md.params {
        if slot > 255 {
            return Err("too many parameters for constructor bridge".to_string());
        }
        code.push(p.kind.load_opcode());
        code.push(slot as u8);
        slot += p.kind.width();
    }
    code.push(0xb8);
    code.extend_from_slice(&helper_ref.to_be_bytes());
    code.push(0xb1);
    let needed = 1 + md.param_width;
    let max_locals = (original_code.max_locals as usize).max(needed).max(1);
    let max_stack = (original_code.max_stack as usize).max(needed).max(1);
    if max_locals > u16::MAX as usize || max_stack > u16::MAX as usize {
        return Err("constructor requires too many locals or stack slots".to_string());
    }
    Ok((code, max_stack as u16, max_locals as u16))
}

fn clinit_bridge_code(
    cf: &mut ClassFile,
    helper_name: Option<&str>,
    class_name: &[u8],
    original_max_locals: u16,
) -> Result<(Vec<u8>, u16, u16), String> {
    let ensure_ref = cf.add_methodref(b"dev/j2n/Loader", b"ensure", b"()V");
    let mut code = Vec::new();
    code.push(0xb8);
    code.extend_from_slice(&ensure_ref.to_be_bytes());
    if let Some(name) = helper_name {
        let helper_ref = cf.add_methodref(class_name, name.as_bytes(), b"()V");
        code.push(0xb8);
        code.extend_from_slice(&helper_ref.to_be_bytes());
    }
    code.push(0xb1);
    Ok((code, 1, original_max_locals.max(1)))
}

fn process_class(
    cf: &mut ClassFile,
    filter: &MethodFilter,
    rust_functions: &mut Vec<String>,
) -> Result<ClassOutcome, String> {
    let original_cf = cf.clone();
    let rust_start = rust_functions.len();
    let class_name = cf.class_name()?.to_vec();
    let is_interface = cf.access_flags & ACC_INTERFACE != 0;
    let n_methods = cf.methods.len();
    let ctor_helper = unique_helper_name(cf, "j2n$init")?;
    let clinit_helper = unique_helper_name(cf, "j2n$clinit")?;
    let mut ctor_helper_descs: Vec<Vec<u8>> = Vec::new();
    let mut converted = 0usize;
    let mut skipped = 0usize;
    let mut clinit_idx = None;

    for idx in 0..n_methods {
        let method = cf.methods[idx].clone();
        if method.access_flags & (ACC_ABSTRACT | ACC_NATIVE) != 0 {
            continue;
        }
        let name = cf.member_name(&method)?.to_vec();
        if name == b"<clinit>" {
            if parse_code_attr(cf, &method)?.is_some() {
                clinit_idx = Some(idx);
            }
            continue;
        }
        if !filter.should_convert(cf, &method) {
            continue;
        }
        if is_interface {
            skipped += 1;
            continue;
        }
        let original_code = match parse_code_attr(cf, &method)? {
            Some(code) => code,
            None => continue,
        };
        if name == b"<init>" {
            let insns = match decode(&original_code.code) {
                Ok(insns) => insns,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            let split = match constructor_split_pc(cf, &original_code, &insns) {
                Ok(split) => split,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            match translate_constructor_body(cf, &method, &ctor_helper, split) {
                Ok(func) => {
                    rust_functions.push(func.rust);
                    let desc = cf.member_desc(&method)?.to_vec();
                    let (bridge, max_stack, max_locals) = constructor_bridge_code(
                        cf,
                        &original_code,
                        split,
                        &ctor_helper,
                        &desc,
                        &class_name,
                    )?;
                    let helper_desc = hidden_descriptor(&class_name, &desc, false)?;
                    if !ctor_helper_descs.contains(&helper_desc) {
                        ctor_helper_descs.push(helper_desc);
                    }
                    let ci = CodeInfo {
                        max_stack,
                        max_locals,
                        code: bridge,
                        exceptions: Vec::new(),
                    };
                    cf.set_method_code(idx, Some(&ci))?;
                    converted += 1;
                }
                Err(_) => skipped += 1,
            }
        } else {
            match translate_method(cf, &method) {
                Ok(func) => {
                    rust_functions.push(func.rust);
                    cf.methods[idx].access_flags |= ACC_NATIVE;
                    cf.set_method_code(idx, None)?;
                    converted += 1;
                }
                Err(_) => skipped += 1,
            }
        }
    }

    if converted > 0 {
        let mut clinit_helper_needed = false;
        if let Some(idx) = clinit_idx {
            let method = cf.methods[idx].clone();
            let original_code = parse_code_attr(cf, &method)?
                .ok_or_else(|| "missing class initializer code".to_string())?;
            match translate_helper_body(cf, &method, &clinit_helper, b"()V") {
                Ok(func) => {
                    rust_functions.push(func.rust);
                    let (bridge, max_stack, max_locals) = clinit_bridge_code(
                        cf,
                        Some(&clinit_helper),
                        &class_name,
                        original_code.max_locals,
                    )?;
                    let ci = CodeInfo {
                        max_stack,
                        max_locals,
                        code: bridge,
                        exceptions: Vec::new(),
                    };
                    cf.set_method_code(idx, Some(&ci))?;
                    clinit_helper_needed = true;
                    converted += 1;
                }
                Err(_) => {
                    *cf = original_cf;
                    rust_functions.truncate(rust_start);
                    return Ok(ClassOutcome {
                        changed: false,
                        converted: 0,
                        skipped: skipped + converted,
                    });
                }
            }
        } else {
            let (bridge, max_stack, max_locals) =
                clinit_bridge_code(cf, None, &class_name, 0)?;
            let ci = CodeInfo {
                max_stack,
                max_locals,
                code: bridge,
                exceptions: Vec::new(),
            };
            let name_index = cf.add_utf8(b"<clinit>");
            let descriptor_index = cf.add_utf8(b"()V");
            cf.methods.push(Member {
                access_flags: ACC_STATIC,
                name_index,
                descriptor_index,
                attributes: Vec::new(),
            });
            let idx = cf.methods.len() - 1;
            cf.set_method_code(idx, Some(&ci))?;
        }

        for desc in &ctor_helper_descs {
            add_native_helper(cf, &ctor_helper, desc);
        }
        if clinit_helper_needed {
            add_native_helper(cf, &clinit_helper, b"()V");
        }
    }

    Ok(ClassOutcome {
        changed: converted > 0,
        converted,
        skipped,
    })
}

fn host_info(host: &str) -> Result<(String, String, String), String> {
    let arch = match host.split('-').next().unwrap_or("") {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "i686" | "i586" => "x86",
        "armv7" | "armv7a" => "arm",
        other => other,
    };
    let lower = host.to_ascii_lowercase();
    let (os, ext) = if lower.contains("windows") {
        ("windows", "dll")
    } else if lower.contains("darwin") || lower.contains("apple") {
        ("macos", "dylib")
    } else if lower.contains("linux") {
        ("linux", "so")
    } else {
        return Err(format!("unsupported rustc host triple: {}", host));
    };
    if arch.is_empty() {
        return Err(format!("could not determine architecture from host triple: {}", host));
    }
    Ok((arch.to_string(), os.to_string(), ext.to_string()))
}

fn find_mingw_bin() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    let scoop_root = env::var_os("SCOOP")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("scoop")));
    if let Some(root) = scoop_root {
        candidates.push(
            root.join("apps")
                .join("mingw")
                .join("current")
                .join("bin"),
        );
    }
    candidates.push(PathBuf::from(r"C:\mingw64\bin"));
    candidates.push(PathBuf::from(r"C:\msys64\mingw64\bin"));
    candidates.push(PathBuf::from(r"C:\msys64\ucrt64\bin"));
    candidates.push(PathBuf::from(r"C:\Program Files\mingw64\bin"));
    candidates.push(PathBuf::from(r"C:\MinGW\bin"));
    candidates.push(PathBuf::from(r"C:\TDM-GCC-64\bin"));
    candidates.into_iter().find(|dir| {
        dir.join("x86_64-w64-mingw32-gcc.exe").is_file()
            || dir.join("aarch64-w64-mingw32-gcc.exe").is_file()
            || dir.join("gcc.exe").is_file()
    })
}

#[cfg(windows)]
fn user_env_var(name: &str) -> Option<String> {
    let output = Command::new("reg")
        .args(["query", r"HKCU\Environment", "/v", name])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next().unwrap_or("");
        if !key.eq_ignore_ascii_case(name) {
            continue;
        }
        let kind = parts.next().unwrap_or("");
        if !kind.starts_with("REG_") {
            continue;
        }
        let value = parts.collect::<Vec<_>>().join(" ");
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

fn rustc_from_env() -> Option<PathBuf> {
    if let Some(value) = env::var_os("J2N_RUSTC") {
        if !value.is_empty() {
            return Some(PathBuf::from(value));
        }
    }
    #[cfg(windows)]
    {
        if let Some(value) = user_env_var("J2N_RUSTC") {
            let value = value.trim();
            if !value.is_empty() {
                return Some(PathBuf::from(value));
            }
        }
    }
    None
}

fn rustc_command(rustc_path: &Path, host: &str) -> Command {
    let mut cmd = Command::new(rustc_path);
    if host.to_ascii_lowercase().contains("windows-gnu") {
        let existing_path = env::var_os("PATH");
        let has_gcc = existing_path.as_ref().map_or(false, |path| {
            env::split_paths(path).any(|dir| {
                dir.join("x86_64-w64-mingw32-gcc.exe").is_file()
                    || dir.join("aarch64-w64-mingw32-gcc.exe").is_file()
                    || dir.join("gcc.exe").is_file()
            })
        });
        if !has_gcc {
            if let Some(mingw_bin) = find_mingw_bin() {
                let mut paths = vec![mingw_bin];
                if let Some(path) = existing_path {
                    paths.extend(env::split_paths(&path));
                }
                if let Ok(joined) = env::join_paths(paths) {
                    cmd.env("PATH", joined);
                }
            }
        }
    }
    cmd
}

fn write_jar(
    path: &Path,
    entries: &[(String, Vec<u8>)],
    extra: &[(String, Vec<u8>)],
) -> Result<(), String> {
    let file = File::create(path).map_err(|e| format!("failed to create {}: {}", path.display(), e))?;
    let mut zw = ZipWriter::new(BufWriter::new(file));
    let extra_names: HashSet<&str> = extra.iter().map(|(n, _)| n.as_str()).collect();
    let write_entry = |zw: &mut ZipWriter<BufWriter<File>>, name: &str, data: &[u8]| -> Result<(), String> {
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zw.start_file(name, opts)
            .map_err(|e| format!("zip start_file {}: {}", name, e))?;
        zw.write_all(data)
            .map_err(|e| format!("zip write {}: {}", name, e))?;
        Ok(())
    };
    for (name, data) in entries {
        if extra_names.contains(name.as_str()) {
            continue;
        }
        write_entry(&mut zw, name, data)?;
    }
    for (name, data) in extra {
        write_entry(&mut zw, name, data)?;
    }
    let mut w = zw.finish().map_err(|e| format!("failed to finish jar: {}", e))?;
    w.flush().map_err(|e| format!("failed to flush jar: {}", e))?;
    Ok(())
}

pub fn run(opts: &Options, log: &mut dyn FnMut(&str)) -> Result<RunResult, String> {
    if !opts.jar.is_file() {
        return Err(format!("input jar not found: {}", opts.jar.display()));
    }
    fs::create_dir_all(&opts.output)
        .map_err(|e| format!("failed to create output directory {}: {}", opts.output.display(), e))?;
    let input_name = opts
        .jar
        .file_name()
        .ok_or_else(|| "input jar has no file name".to_string())?
        .to_os_string();
    let output_jar = opts.output.join(&input_name);
    let canon_in = fs::canonicalize(&opts.jar)
        .map_err(|e| format!("failed to resolve input path: {}", e))?;
    let canon_out = fs::canonicalize(&opts.output)
        .map_err(|e| format!("failed to resolve output path: {}", e))?
        .join(&input_name);
    if canon_in == canon_out {
        return Err("output jar would overwrite the input jar; choose a different output directory".to_string());
    }

    let filter = MethodFilter::from_files(
        opts.whitelist.as_deref(),
        opts.blacklist.as_deref(),
        opts.annotations,
    )?;

    log("Reading input jar...");
    let input_file = File::open(&opts.jar)
        .map_err(|e| format!("failed to open {}: {}", opts.jar.display(), e))?;
    let mut archive = ZipArchive::new(input_file)
        .map_err(|e| format!("failed to open jar: {}", e))?;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(archive.len());
    let mut rust_functions: Vec<String> = Vec::new();
    let mut converted_methods = 0usize;
    let mut skipped_methods = 0usize;
    let mut converted_classes = 0usize;
    let mut total_classes = 0usize;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("failed to read jar entry {}: {}", i, e))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|e| format!("bad jar entry name: {}", e))?
            .into_owned();
        let mut data = Vec::new();
        entry
            .read_to_end(&mut data)
            .map_err(|e| format!("failed to read {}: {}", name, e))?;
        drop(entry);
        if strip_entry(&name) {
            continue;
        }
        if name == "module-info.class" || name.ends_with("/module-info.class") {
            if let Ok(mut cf) = ClassFile::parse(&data) {
                if cf.add_module_package(b"dev/j2n").is_ok() {
                    data = cf.to_bytes();
                }
            }
            entries.push((name, data));
            continue;
        }
        if !name.starts_with("META-INF/")
            && name.ends_with(".class")
            && !name.ends_with("module-info.class")
        {
            total_classes += 1;
            if let Ok(mut cf) = ClassFile::parse(&data) {
                let outcome = process_class(&mut cf, &filter, &mut rust_functions)?;
                converted_methods += outcome.converted;
                skipped_methods += outcome.skipped;
                if outcome.changed {
                    converted_classes += 1;
                    data = cf.to_bytes();
                }
            }
        }
        entries.push((name, data));
    }

    log(&format!(
        "Scanned {} classes: converted {} methods in {} classes, kept {} methods as bytecode",
        total_classes, converted_methods, converted_classes, skipped_methods
    ));

    if converted_methods == 0 {
        log("No methods were converted; writing unchanged jar");
        write_jar(&output_jar, &entries, &[])?;
        return Ok(RunResult {
            output_jar,
            native_lib: None,
            converted_methods,
            converted_classes,
            skipped_methods,
        });
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let build_dir = if opts.keep_sources {
        opts.output.join("j2n-gen")
    } else {
        std::env::temp_dir().join(format!("j2n-gen-{}-{}", std::process::id(), stamp))
    };
    fs::create_dir_all(&build_dir)
        .map_err(|e| format!("failed to create build dir {}: {}", build_dir.display(), e))?;
    let src_path = build_dir.join("native.rs");
    let mut source = String::with_capacity(RUNTIME.len() + rust_functions.len() * 4096 + 512);
    source.push_str(
        "#![allow(unsafe_op_in_unsafe_fn, non_snake_case, non_camel_case_types, non_upper_case_globals, unused_variables, unused_mut, unused_labels, dead_code, unused_parens, unused_assignments, unused_must_use, unused_unsafe, unused_braces, unused_comparisons, unreachable_code, unreachable_patterns, overflowing_literals)]\n",
    );
    source.push_str(RUNTIME);
    source.push('\n');
    for f in &rust_functions {
        source.push_str(f);
        source.push('\n');
    }
    fs::write(&src_path, &source)
        .map_err(|e| format!("failed to write {}: {}", src_path.display(), e))?;

    let rustc_path = opts
        .rustc
        .clone()
        .or_else(rustc_from_env)
        .unwrap_or_else(|| PathBuf::from("rustc"));
    let vv = Command::new(&rustc_path)
        .arg("-vV")
        .output()
        .map_err(|e| format!("failed to run rustc '{}': {}", rustc_path.display(), e))?;
    if !vv.status.success() {
        return Err(format!(
            "rustc -vV failed: {}",
            String::from_utf8_lossy(&vv.stderr).trim()
        ));
    }
    let vv_text = String::from_utf8_lossy(&vv.stdout);
    let host = vv_text
        .lines()
        .find_map(|l| l.strip_prefix("host: "))
        .ok_or_else(|| "could not determine host triple from rustc -vV".to_string())?
        .trim()
        .to_string();
    let (arch, os_name, ext) = host_info(&host)?;
    let lib_name = format!("{}-{}.{}", arch, os_name, ext);
    let lib_path = build_dir.join(&lib_name);

    log(&format!(
        "Compiling native library ({}) with {}...",
        host,
        rustc_path.display()
    ));
    let compile = rustc_command(&rustc_path, &host)
        .arg("--edition=2021")
        .arg("--crate-type=cdylib")
        .arg("-O")
        .arg(&src_path)
        .arg("-o")
        .arg(&lib_path)
        .output()
        .map_err(|e| format!("failed to run rustc '{}': {}", rustc_path.display(), e))?;
    if !compile.status.success() {
        let stdout = String::from_utf8_lossy(&compile.stdout);
        let stderr = String::from_utf8_lossy(&compile.stderr);
        let msg = if stderr.contains("linker `link.exe` not found")
            || stderr.contains("msvc targets depend on the msvc linker")
        {
            format!(
                "rustc failed: the MSVC linker `link.exe` was not found.\nInstall the Visual Studio C++ Build Tools, or use a GNU Rust toolchain with --rustc, J2N_RUSTC, or the GUI's rustc path field.\n{}",
                stderr.trim()
            )
        } else {
            format!(
                "rustc failed ({}):\n{}\n{}",
                compile.status,
                stdout.trim(),
                stderr.trim()
            )
        };
        if !opts.keep_sources {
            let _ = fs::remove_dir_all(&build_dir);
        }
        return Err(msg);
    }
    let lib_bytes =
        fs::read(&lib_path).map_err(|e| format!("failed to read {}: {}", lib_path.display(), e))?;

    let plain_name = opts
        .plain_lib_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mut extra: Vec<(String, Vec<u8>)> = Vec::new();
    let mut native_lib_out: Option<PathBuf> = None;

    let loader = if let Some(pn) = plain_name {
        let plain_file = if os_name == "windows" {
            format!("{}.{}", pn, ext)
        } else {
            format!("lib{}.{}", pn, ext)
        };
        let dest = opts.output.join(plain_file);
        fs::copy(&lib_path, &dest)
            .map_err(|e| format!("failed to copy native library to {}: {}", dest.display(), e))?;
        native_lib_out = Some(dest);
        build_loader_class(LOADER_PLAIN_CLASS, &[(b"__J2N_LIB_NAME__", pn.as_bytes())])?
    } else {
        let dir = opts
            .custom_lib_dir
            .as_deref()
            .map(|s| s.replace('\\', "/"))
            .map(|s| s.trim_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "native0".to_string());
        let lib_entry = format!("{}/{}", dir, lib_name);
        let suffix = format!(".{}", ext);
        extra.push((lib_entry.clone(), lib_bytes));
        build_loader_class(
            LOADER_CLASS,
            &[
                (b"__J2N_LIB_ENTRY__", lib_entry.as_bytes()),
                (b"__J2N_LIB_SUFFIX__", suffix.as_bytes()),
            ],
        )?
    };
    extra.push(("dev/j2n/Loader.class".to_string(), loader));

    write_jar(&output_jar, &entries, &extra)?;
    log(&format!("Wrote {}", output_jar.display()));
    if opts.keep_sources {
        log(&format!("Generated Rust source kept in {}", build_dir.display()));
        native_lib_out = Some(lib_path);
    } else {
        let _ = fs::remove_dir_all(&build_dir);
    }

    Ok(RunResult {
        output_jar,
        native_lib: native_lib_out,
        converted_methods,
        converted_classes,
        skipped_methods,
    })
}
