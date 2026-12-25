use crate::bytecode::{decode, Insn, InsnKind};
use crate::classfile::{
    parse_code_attr, ClassFile, CodeInfo, Member, ACC_ABSTRACT, ACC_INTERFACE, ACC_NATIVE,
    ACC_PRIVATE, ACC_STATIC, ACC_SYNTHETIC,
};
const ACC_PUBLIC: u16 = 0x0001;
use crate::descriptor::{hidden_descriptor, parse_method_descriptor};
use crate::filter::MethodFilter;
use crate::loader::{embedded_loader, plain_loader};
use crate::runtime_rs::RUNTIME;
use crate::translate::{jni_symbol, translate_constructor_body, translate_helper_body, translate_method};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::fmt::Write as FmtWrite;
use std::hash::{Hash, Hasher};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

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
    pub linker: Option<PathBuf>,
    pub debug_report: bool,
}

#[derive(Clone, Debug)]
pub struct RunResult {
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

struct ClinitGuard {
    class: Vec<u8>,
    symbol: String,
    parent: Option<Vec<u8>>,
    helper_symbol: Option<String>,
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

fn byte_string_lit(bytes: &[u8]) -> String {
    let mut s = String::from("b\"");
    for &b in bytes {
        match b {
            b'\\' => s.push_str("\\\\"),
            b'"' => s.push_str("\\\""),
            0x20..=0x7e => s.push(b as char),
            _ => {
                let _ = write!(s, "\\x{:02x}", b);
            }
        }
    }
    s.push('"');
    s
}

fn manifest_main(data: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(data);
    for line in text.lines() {
        if line.len() >= 11 && line[..11].eq_ignore_ascii_case("Main-Class:") {
            return Some(line[11..].trim().to_string());
        }
    }
    None
}

fn rewrite_manifest(data: &[u8], new_main: &str) -> Option<Vec<u8>> {
    let text = String::from_utf8_lossy(data);
    let mut out = String::new();
    let mut lines = text.lines().peekable();
    let mut found = false;
    while let Some(line) = lines.next() {
        if !found && line.len() >= 11 && line[..11].eq_ignore_ascii_case("Main-Class:") {
            out.push_str("Main-Class: ");
            out.push_str(new_main);
            out.push_str("\r\n");
            found = true;
            while lines.peek().map_or(false, |l| l.starts_with(' ')) {
                lines.next();
            }
        } else {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    if found {
        Some(out.into_bytes())
    } else {
        None
    }
}

fn class_has_main(cf: &ClassFile) -> Result<bool, String> {
    for method in &cf.methods {
        if method.access_flags & (ACC_STATIC | ACC_PUBLIC) != (ACC_STATIC | ACC_PUBLIC)
        {
            continue;
        }
        if cf.member_name(method)? != b"main" {
            continue;
        }
        let desc = cf.member_desc(method)?;
        if desc == b"([Ljava/lang/String;)V" {
            return Ok(true);
        }
    }
    Ok(false)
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
    guard_symbol: &str,
    keep_clinit: bool,
    guards: &mut Vec<ClinitGuard>,
) -> Result<ClassOutcome, String> {
    let original_cf = cf.clone();
    let rust_start = rust_functions.len();
    let class_name = cf.class_name()?.to_vec();
    let parent = if cf.super_class == 0 {
        None
    } else {
        Some(cf.cp_class_name(cf.super_class)?.to_vec())
    };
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
            match translate_constructor_body(cf, &method, &ctor_helper, split, Some(guard_symbol)) {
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
            match translate_method(cf, &method, Some(guard_symbol)) {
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
        let mut clinit_helper_symbol = None;
        if let Some(idx) = clinit_idx {
            let method = cf.methods[idx].clone();
            let original_code = parse_code_attr(cf, &method)?
                .ok_or_else(|| "missing class initializer code".to_string())?;
            match translate_helper_body(cf, &method, &clinit_helper, b"()V", None) {
                Ok(func) => {
                    rust_functions.push(func.rust);
                    clinit_helper_symbol = Some(jni_symbol(&class_name, clinit_helper.as_bytes(), b"()V"));
                    let (bridge, max_stack, max_locals) = clinit_bridge_code(
                        cf,
                        if keep_clinit { Some(&clinit_helper) } else { None },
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
        if clinit_helper_symbol.is_some() {
            add_native_helper(cf, &clinit_helper, b"()V");
        }
        guards.push(ClinitGuard {
            class: class_name,
            symbol: guard_symbol.to_string(),
            parent,
            helper_symbol: clinit_helper_symbol,
        });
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

pub fn find_mingw_bin() -> Option<PathBuf> {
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

pub fn resolve_rustc(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit {
        return path;
    }
    if let Some(path) = rustc_from_env() {
        return path;
    }
    if let Some(home) = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")) {
        let cargo_bin = PathBuf::from(home).join(".cargo").join("bin");
        let candidate = cargo_bin.join(if cfg!(windows) { "rustc.exe" } else { "rustc" });
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("rustc")
}

fn rustc_command(rustc_path: &Path, host: &str, linker: Option<&Path>) -> Command {
    let mut cmd = Command::new(rustc_path);
    let existing_path = env::var_os("PATH");
    let mut prefix: Vec<PathBuf> = Vec::new();
    if let Some(linker) = linker {
        if let Some(parent) = linker.parent() {
            prefix.push(parent.to_path_buf());
        }
        if let Some(name) = linker.file_name().and_then(|s| s.to_str()) {
            if name.to_ascii_lowercase().contains("gcc") || name.to_ascii_lowercase().contains("clang") {
                cmd.arg("-C").arg(format!("linker={}", linker.display()));
            }
        }
    }
    if host.to_ascii_lowercase().contains("windows-gnu") {
        let has_gcc = existing_path.as_ref().map_or(false, |path| {
            env::split_paths(path).any(|dir| {
                dir.join("x86_64-w64-mingw32-gcc.exe").is_file()
                    || dir.join("aarch64-w64-mingw32-gcc.exe").is_file()
                    || dir.join("gcc.exe").is_file()
            })
        });
        if !has_gcc {
            if let Some(mingw_bin) = find_mingw_bin() {
                prefix.push(mingw_bin);
            }
        }
    }
    if !prefix.is_empty() || existing_path.is_some() {
        let mut paths = prefix;
        if let Some(path) = existing_path {
            paths.extend(env::split_paths(&path));
        }
        if let Ok(joined) = env::join_paths(paths) {
            cmd.env("PATH", joined);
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

fn collect_bytecode_field_refs(
    entries: &[(String, Vec<u8>)],
) -> HashSet<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let mut refs = HashSet::new();
    for (name, data) in entries {
        if !name.ends_with(".class") {
            continue;
        }
        if let Ok(cf) = ClassFile::parse(data) {
            for method in &cf.methods {
                if let Ok(Some(code)) = parse_code_attr(&cf, method) {
                    if let Ok(insns) = decode(&code.code) {
                        for insn in &insns {
                            if matches!(insn.op, 0xb2..=0xb5) {
                                if let InsnKind::U16(idx) = insn.kind {
                                    if let Ok((owner, field, desc)) = cf.resolve_member_ref(idx) {
                                        refs.insert((owner.to_vec(), field.to_vec(), desc.to_vec()));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    refs
}

fn strip_moved_fields(
    entries: &mut [(String, Vec<u8>)],
    bytecode_refs: &HashSet<(Vec<u8>, Vec<u8>, Vec<u8>)>,
    converted_classes: &HashSet<Vec<u8>>,
) -> Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let mut moved = Vec::new();
    for (name, data) in entries.iter_mut() {
        if !name.ends_with(".class") || name.ends_with("module-info.class") {
            continue;
        }
        if let Ok(mut cf) = ClassFile::parse(data) {
            let class_name = match cf.class_name() {
                Ok(n) => n.to_vec(),
                Err(_) => continue,
            };
            if !converted_classes.contains(&class_name) {
                continue;
            }
            let mut keep = Vec::with_capacity(cf.fields.len());
            for f in &cf.fields {
                let key = (
                    class_name.clone(),
                    cf.cp_utf8(f.name_index).unwrap_or_default().to_vec(),
                    cf.cp_utf8(f.descriptor_index).unwrap_or_default().to_vec(),
                );
                if bytecode_refs.contains(&key) {
                    keep.push(true);
                } else {
                    moved.push(key);
                    keep.push(false);
                }
            }
            let changed = keep.iter().any(|&k| !k);
            let mut iter = keep.into_iter();
            cf.fields.retain(|_| iter.next().unwrap_or(true));
            if changed {
                *data = cf.to_bytes();
            }
        }
    }
    moved.sort();
    moved.dedup();
    moved
}

pub fn run(opts: &Options, log: &mut dyn FnMut(&str)) -> Result<RunResult, String> {
    let started = std::time::Instant::now();
    let mut compile_seconds: Option<f64> = None;
    let target_host: String;
    let target_lib: String;
    let rustc_used: String;
    if !opts.jar.is_file() {
        return Err(format!("input jar not found: {}", opts.jar.display()));
    }
    log(&format!("Preparing output directory: {}", opts.output.display()));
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

    log(&format!(
        "Loading method filters (whitelist: {}, blacklist: {}, annotations: {})",
        opts.whitelist
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "none".to_string()),
        opts.blacklist
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "none".to_string()),
        if opts.annotations { "on" } else { "off" }
    ));
    let filter = MethodFilter::from_files(
        opts.whitelist.as_deref(),
        opts.blacklist.as_deref(),
        opts.annotations,
    )?;

    log(&format!("Reading input jar: {}", opts.jar.display()));
    let input_file = File::open(&opts.jar)
        .map_err(|e| format!("failed to open {}: {}", opts.jar.display(), e))?;
    let mut archive = ZipArchive::new(input_file)
        .map_err(|e| format!("failed to open jar: {}", e))?;
    let mut class_entries = 0usize;
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().unwrap_or_default();
            if !name.starts_with("META-INF/")
                && name.ends_with(".class")
                && !name.ends_with("module-info.class")
            {
                class_entries += 1;
            }
        }
    }
    log(&format!(
        "Input jar contains {} entries ({} classes)",
        archive.len(),
        class_entries
    ));
    let mut entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(archive.len());
    let mut guards: Vec<ClinitGuard> = Vec::new();
    let mut original_main: Option<String> = None;
    let mut rust_functions: Vec<String> = Vec::new();
    let mut converted_methods = 0usize;
    let mut skipped_methods = 0usize;
    let mut converted_classes = 0usize;
    let mut converted_class_names: HashSet<Vec<u8>> = HashSet::new();
    let mut total_classes = 0usize;
    let mut class_index = 0usize;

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
        if name == "META-INF/MANIFEST.MF" {
            original_main = manifest_main(&data).filter(|m| m != "dev/j2n/Loader");
        }
        if name == "module-info.class" || name.ends_with("/module-info.class") {
            log(&format!("Updating module-info: {}", name));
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
            class_index += 1;
            log(&format!(
                "Converting class {}/{}: {}",
                class_index, class_entries, name
            ));
            if let Ok(mut cf) = ClassFile::parse(&data) {
                let keep_clinit = original_main.is_none() && class_has_main(&cf).unwrap_or(false);
                let guard_symbol = format!("clinit_ensure_{}", class_index);
                let outcome = process_class(
                    &mut cf,
                    &filter,
                    &mut rust_functions,
                    &guard_symbol,
                    keep_clinit,
                    &mut guards,
                )?;
                log(&format!(
                    "  -> {} converted, {} kept as bytecode",
                    outcome.converted, outcome.skipped
                ));
                converted_methods += outcome.converted;
                skipped_methods += outcome.skipped;
                if outcome.changed {
                    converted_classes += 1;
                    if let Ok(name) = cf.class_name() {
                        converted_class_names.insert(name.to_vec());
                    }
                    data = cf.to_bytes();
                }
            } else {
                log("  -> skipped (unable to parse class file)");
            }
        }
        entries.push((name, data));
    }

    log(&format!(
        "Scanned {} classes: converted {} methods in {} classes, kept {} methods as bytecode",
        total_classes, converted_methods, converted_classes, skipped_methods
    ));

    if converted_methods == 0 {
        log(&format!(
            "No methods were converted; writing jar: {}",
            output_jar.display()
        ));
        write_jar(&output_jar, &entries, &[])?;
        log(&format!("Wrote {}", output_jar.display()));
        log(&format!("Total time: {:.2}s", started.elapsed().as_secs_f64()));
        if opts.debug_report {
            let report_path = opts.output.join("j2n-debug.txt");
            let mut body = String::new();
            let _ = writeln!(body, "j2n debug report");
            let _ = writeln!(body, "version: {}", env!("CARGO_PKG_VERSION"));
            let _ = writeln!(body, "input: {}", opts.jar.display());
            let _ = writeln!(body, "output: {}", output_jar.display());
            let _ = writeln!(body, "converted_methods: {}", converted_methods);
            let _ = writeln!(body, "converted_classes: {}", converted_classes);
            let _ = writeln!(body, "skipped_methods: {}", skipped_methods);
            let _ = writeln!(body, "total_seconds: {:.2}", started.elapsed().as_secs_f64());
            fs::write(&report_path, body)
                .map_err(|e| format!("failed to write {}: {}", report_path.display(), e))?;
            log(&format!("Wrote debug report: {}", report_path.display()));
        }
        return Ok(RunResult {
            output_jar,
            native_lib: None,
            converted_methods,
            converted_classes,
            skipped_methods,
        });
    }

    let bytecode_refs = collect_bytecode_field_refs(&entries);
    let moved_fields = strip_moved_fields(&mut entries, &bytecode_refs, &converted_class_names);
    log(&format!(
        "Moved {} class fields to native storage",
        moved_fields.len()
    ));
    if original_main.is_some() {
        log("Bootstrap loader will initialize native library before original Main-Class");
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
    let mut moved_table = String::from("const MOVED_FIELDS: &[(&[u8], &[u8], &[u8])] = &[\n");
    for (owner, name, desc) in &moved_fields {
        let _ = writeln!(
            moved_table,
            "    ({}, {}, {}),",
            byte_string_lit(owner),
            byte_string_lit(name),
            byte_string_lit(desc)
        );
    }
    moved_table.push_str("];");
    source = source.replace(
        "const MOVED_FIELDS: &[(&[u8], &[u8], &[u8])] = &[];",
        &moved_table,
    );
    let guard_map: HashMap<Vec<u8>, String> = guards
        .iter()
        .map(|g| (g.class.clone(), g.symbol.clone()))
        .collect();
    let mut guard_code = String::new();
    let mut dispatch_code = String::from("unsafe fn clinit_dispatch(env: *mut JniEnv, owner: &[u8], cls: jclass) {\n    match owner {\n");
    for (i, g) in guards.iter().enumerate() {
        let parent_call = g
            .parent
            .as_ref()
            .and_then(|p| guard_map.get(p))
            .map(|sym| format!("        {}(env, _clazz);\n", sym))
            .unwrap_or_default();
        let helper_call = match &g.helper_symbol {
            Some(sym) => format!(
                "        {}(env, find_class(env, {}));\n",
                sym,
                byte_string_lit(&g.class)
            ),
            None => String::new(),
        };
        let _ = writeln!(
            guard_code,
            "static CLINIT_ONCE_{}: Once = Once::new();\nthread_local! {{ static CLINIT_ACTIVE_{}: std::cell::Cell<bool> = const {{ std::cell::Cell::new(false) }}; }}\nunsafe fn {}(env: *mut JniEnv, _clazz: jclass) {{\n    if CLINIT_ACTIVE_{}.with(|a| a.get()) {{ return; }}\n    CLINIT_ONCE_{}.call_once(|| {{\n        CLINIT_ACTIVE_{}.with(|a| a.set(true));\n{}{}        CLINIT_ACTIVE_{}.with(|a| a.set(false));\n    }});\n}}",
            i, i, g.symbol, i, i, i, parent_call, helper_call, i
        );
        let _ = writeln!(
            dispatch_code,
            "        {} => {}(env, cls),",
            byte_string_lit(&g.class),
            g.symbol
        );
    }
    dispatch_code.push_str("        _ => {}\n    }\n}");
    source = source.replace(
        "unsafe fn clinit_dispatch(_env: *mut JniEnv, _owner: &[u8], _cls: jclass) {}",
        &dispatch_code,
    );
    source.push_str(&guard_code);
    for f in &rust_functions {
        source.push_str(f);
        source.push('\n');
    }
    log(&format!(
        "Writing generated Rust source: {} ({} methods, {} bytes)",
        src_path.display(),
        rust_functions.len(),
        source.len()
    ));
    fs::write(&src_path, &source)
        .map_err(|e| format!("failed to write {}: {}", src_path.display(), e))?;

    let rustc_path = resolve_rustc(opts.rustc.clone());
    rustc_used = rustc_path.display().to_string();
    log(&format!("Checking rustc version: {}", rustc_path.display()));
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
    target_host = host.clone();
    target_lib = lib_name.clone();

    log(&format!("Rust host target: {} (library {})", host, lib_name));
    let compile_flags = "opt-level=2 debuginfo=0 strip=debuginfo";
    let mut key_hasher = DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut key_hasher);
    vv_text.hash(&mut key_hasher);
    host.hash(&mut key_hasher);
    compile_flags.hash(&mut key_hasher);
    rustc_path.to_string_lossy().hash(&mut key_hasher);
    opts.linker.as_ref().map(|p| p.to_string_lossy().into_owned()).hash(&mut key_hasher);
    source.hash(&mut key_hasher);
    let cache_key = format!("{:016x}", key_hasher.finish());
    let cache_dir = env::temp_dir().join("j2n-native-cache");
    let cache_path = cache_dir.join(format!("{}-{}.{}", env!("CARGO_PKG_VERSION"), cache_key, ext));
    let mut lib_bytes = Vec::new();
    let mut cache_hit = false;
    if cache_path.is_file() {
        if let Ok(bytes) = fs::read(&cache_path) {
            fs::copy(&cache_path, &lib_path)
                .map_err(|e| format!("failed to restore cached native library: {}", e))?;
            log(&format!(
                "Using cached native library: {} ({} bytes)",
                cache_path.display(),
                bytes.len()
            ));
            lib_bytes = bytes;
            cache_hit = true;
        }
    }
    if !cache_hit {
        log(&format!(
            "Compiling native library ({}) with {}...",
            host,
            rustc_path.display()
        ));
        let compile_start = std::time::Instant::now();
        let compile = rustc_command(&rustc_path, &host, opts.linker.as_deref())
            .arg("--edition=2021")
            .arg("--crate-type=cdylib")
            .arg("-C")
            .arg("opt-level=2")
            .arg("-C")
            .arg("debuginfo=0")
            .arg("-C")
            .arg("strip=debuginfo")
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
                    "rustc failed: the MSVC linker `link.exe` was not found.\nInstall the Visual Studio C++ Build Tools, or use a GNU Rust toolchain with --rustc, J2N_RUSTC, or the GUI's Dependencies path fields.\n{}",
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
        lib_bytes = fs::read(&lib_path)
            .map_err(|e| format!("failed to read {}: {}", lib_path.display(), e))?;
        let secs = compile_start.elapsed().as_secs_f64();
        compile_seconds = Some(secs);
        log(&format!(
            "Compiled native library: {} bytes in {:.2}s",
            lib_bytes.len(),
            secs
        ));
        if fs::create_dir_all(&cache_dir).is_ok() {
            let file_name = cache_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| cache_key.clone());
            let tmp = cache_path.with_file_name(format!(
                "{}.{}.tmp",
                file_name,
                std::process::id()
            ));
            if fs::copy(&lib_path, &tmp).is_ok() {
                if fs::rename(&tmp, &cache_path).is_err() {
                    let _ = fs::remove_file(&tmp);
                }
            } else {
                let _ = fs::remove_file(&tmp);
            }
        }
    }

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
        log(&format!("Copying native library to {}", dest.display()));
        fs::copy(&lib_path, &dest)
            .map_err(|e| format!("failed to copy native library to {}: {}", dest.display(), e))?;
        native_lib_out = Some(dest);
        plain_loader(pn, original_main.as_deref())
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
        log(&format!("Embedding native library at jar entry {}", lib_entry));
        extra.push((lib_entry.clone(), lib_bytes));
        embedded_loader(&lib_entry, &suffix, original_main.as_deref())
    };
    extra.push(("dev/j2n/Loader.class".to_string(), loader));
    if let Some(main) = original_main.as_deref() {
        if let Some((_, manifest)) = entries
            .iter()
            .find(|(n, _)| n == "META-INF/MANIFEST.MF")
            .cloned()
        {
            if let Some(rewritten) = rewrite_manifest(&manifest, "dev.j2n.Loader") {
                log(&format!(
                    "Rewriting manifest Main-Class {} -> dev.j2n.Loader",
                    main
                ));
                extra.push(("META-INF/MANIFEST.MF".to_string(), rewritten));
            }
        }
    }

    log(&format!("Writing output jar: {}", output_jar.display()));
    write_jar(&output_jar, &entries, &extra)?;
    log(&format!("Wrote {}", output_jar.display()));
    if opts.keep_sources {
        log(&format!("Generated Rust source kept in {}", build_dir.display()));
        native_lib_out = Some(lib_path);
    } else {
        let _ = fs::remove_dir_all(&build_dir);
    }
    log(&format!("Total time: {:.2}s", started.elapsed().as_secs_f64()));
    if opts.debug_report {
        let report_path = opts.output.join("j2n-debug.txt");
        let mut body = String::new();
        let _ = writeln!(body, "j2n debug report");
        let _ = writeln!(body, "version: {}", env!("CARGO_PKG_VERSION"));
        let _ = writeln!(body, "input: {}", opts.jar.display());
        let _ = writeln!(body, "output: {}", output_jar.display());
        let _ = writeln!(body, "rustc: {}", rustc_used);
        let _ = writeln!(body, "linker: {}", opts.linker.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "<default>".to_string()));
        let _ = writeln!(body, "target: {} ({})", target_host, target_lib);
        let _ = writeln!(body, "annotations: {}", opts.annotations);
        let _ = writeln!(body, "keep_sources: {}", opts.keep_sources);
        let _ = writeln!(body, "custom_lib_dir: {}", opts.custom_lib_dir.as_deref().unwrap_or("<default>"));
        let _ = writeln!(body, "plain_lib_name: {}", opts.plain_lib_name.as_deref().unwrap_or("<embedded>"));
        let _ = writeln!(body, "whitelist: {}", opts.whitelist.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "<none>".to_string()));
        let _ = writeln!(body, "blacklist: {}", opts.blacklist.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "<none>".to_string()));
        let _ = writeln!(body, "converted_methods: {}", converted_methods);
        let _ = writeln!(body, "converted_classes: {}", converted_classes);
        let _ = writeln!(body, "skipped_methods: {}", skipped_methods);
        let _ = writeln!(body, "cache_hit: {}", cache_hit);
        if let Some(secs) = compile_seconds { let _ = writeln!(body, "compile_seconds: {:.2}", secs); }
        let _ = writeln!(body, "total_seconds: {:.2}", started.elapsed().as_secs_f64());
        fs::write(&report_path, body)
            .map_err(|e| format!("failed to write {}: {}", report_path.display(), e))?;
        log(&format!("Wrote debug report: {}", report_path.display()));
    }

    Ok(RunResult {
        output_jar,
        native_lib: native_lib_out,
        converted_methods,
        converted_classes,
        skipped_methods,
    })
}
