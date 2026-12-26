use crate::bytecode::{decode, InsnKind};
use crate::classfile::{Attribute, ClassFile, Cp, Reader};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default)]
pub struct ObfuscateOptions {
    pub classes: bool,
    pub fields: bool,
    pub methods: bool,
    pub strip_debug: bool,
}

impl ObfuscateOptions {
    pub fn any(&self) -> bool {
        self.classes || self.fields || self.methods || self.strip_debug
    }
}

pub struct ObfuscationResult {
    pub original_names: HashMap<Vec<u8>, Vec<u8>>,
    pub original_methods: HashMap<(Vec<u8>, Vec<u8>), Vec<u8>>,
    pub main_class: Option<String>,
}

const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const RESERVED: &[&[u8]] = &[b"do", b"if"];
const METHOD_SKIP: &[&[u8]] = &[
    b"<init>",
    b"<clinit>",
    b"main",
    b"toString",
    b"hashCode",
    b"equals",
    b"compareTo",
    b"compare",
    b"clone",
    b"finalize",
    b"getClass",
    b"wait",
    b"notify",
    b"notifyAll",
    b"valueOf",
    b"values",
    b"ordinal",
    b"name",
    b"writeObject",
    b"readObject",
    b"readResolve",
    b"writeReplace",
    b"iterator",
    b"close",
    b"flush",
    b"run",
    b"call",
];

fn random_state() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut h = DefaultHasher::new();
    nanos.hash(&mut h);
    std::process::id().hash(&mut h);
    h.finish() | 1
}

fn next_rand(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn two_letter_pool(state: &mut u64) -> Vec<Vec<u8>> {
    let mut pool: Vec<[u8; 2]> = Vec::with_capacity(ALPHABET.len() * ALPHABET.len());
    for &a in ALPHABET {
        for &b in ALPHABET {
            let name = [a, b];
            if RESERVED.contains(&name.as_slice()) {
                continue;
            }
            pool.push(name);
        }
    }
    for i in (1..pool.len()).rev() {
        let j = (next_rand(state) as usize) % (i + 1);
        pool.swap(i, j);
    }
    pool.into_iter().map(|n| n.to_vec()).collect()
}

struct Utf8Pool {
    map: HashMap<Vec<u8>, u16>,
}

impl Utf8Pool {
    fn new(cf: &ClassFile) -> Self {
        let mut map = HashMap::new();
        for (i, cp) in cf.cp.iter().enumerate().skip(1) {
            if let Cp::Utf8(v) = cp {
                map.insert(v.clone(), i as u16);
            }
        }
        Utf8Pool { map }
    }

    fn get(&mut self, cf: &mut ClassFile, bytes: &[u8]) -> Result<u16, String> {
        if let Some(&idx) = self.map.get(bytes) {
            return Ok(idx);
        }
        if cf.cp.len() >= u16::MAX as usize {
            return Err("constant pool overflow while obfuscating".to_string());
        }
        let idx = cf.cp.len() as u16;
        cf.cp.push(Cp::Utf8(bytes.to_vec()));
        self.map.insert(bytes.to_vec(), idx);
        Ok(idx)
    }
}

fn cp_class_utf8(cf: &ClassFile, idx: u16) -> Option<Vec<u8>> {
    match cf.cp.get(idx as usize) {
        Some(Cp::Class(n)) => match cf.cp.get(*n as usize) {
            Some(Cp::Utf8(v)) => Some(v.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn cp_name_and_type_owned(cf: &ClassFile, idx: u16) -> Option<(Vec<u8>, Vec<u8>)> {
    match cf.cp.get(idx as usize) {
        Some(Cp::NameAndType(n, d)) => {
            let name = match cf.cp.get(*n as usize) {
                Some(Cp::Utf8(v)) => v.clone(),
                _ => return None,
            };
            let desc = match cf.cp.get(*d as usize) {
                Some(Cp::Utf8(v)) => v.clone(),
                _ => return None,
            };
            Some((name, desc))
        }
        _ => None,
    }
}

fn rewrite_descriptor(bytes: &[u8], class_map: &HashMap<Vec<u8>, Vec<u8>>) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut changed = false;
    while i < bytes.len() {
        if bytes[i] == b'L' {
            if let Some(end) = bytes[i + 1..].iter().position(|&b| b == b';') {
                let name = &bytes[i + 1..i + 1 + end];
                if let Some(new_name) = class_map.get(name) {
                    out.push(b'L');
                    out.extend_from_slice(new_name);
                    out.push(b';');
                    i += end + 2;
                    changed = true;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    if changed {
        Some(out)
    } else {
        None
    }
}

fn rewrite_desc_index(
    cf: &mut ClassFile,
    pool: &mut Utf8Pool,
    idx: &mut u16,
    class_map: &HashMap<Vec<u8>, Vec<u8>>,
) -> Result<(), String> {
    let new_desc = match cf.cp.get(*idx as usize) {
        Some(Cp::Utf8(v)) => rewrite_descriptor(v, class_map),
        _ => None,
    };
    if let Some(d) = new_desc {
        *idx = pool.get(cf, &d)?;
    }
    Ok(())
}

fn rewrite_class_index(
    cf: &mut ClassFile,
    pool: &mut Utf8Pool,
    idx: u16,
    class_map: &HashMap<Vec<u8>, Vec<u8>>,
) -> Result<(), String> {
    let new_name = cp_class_utf8(cf, idx).and_then(|n| class_map.get(&n).cloned());
    if let Some(name) = new_name {
        let ni = pool.get(cf, &name)?;
        cf.cp[idx as usize] = Cp::Class(ni);
    }
    Ok(())
}

fn filter_attributes(
    cp: &[Cp],
    attrs: &mut Vec<Attribute>,
    strip_names: bool,
) {
    let mut keep = Vec::with_capacity(attrs.len());
    for a in attrs.drain(..) {
        let name = match cp.get(a.name_index as usize) {
            Some(Cp::Utf8(v)) => v.as_slice(),
            _ => b"",
        };
        let drop = name == b"SourceFile"
            || name == b"SourceDebugExtension"
            || (strip_names && name == b"Signature");
        if !drop {
            keep.push(a);
        }
    }
    *attrs = keep;
}

fn filter_code_attrs(
    cp: &[Cp],
    info: &[u8],
    strip_debug: bool,
    strip_names: bool,
) -> Vec<u8> {
    let mut r = Reader::new(info);
    let Ok(max_stack) = r.u2() else { return info.to_vec() };
    let Ok(max_locals) = r.u2() else { return info.to_vec() };
    let Ok(code_len) = r.u4() else { return info.to_vec() };
    let Ok(code) = r.bytes(code_len as usize) else { return info.to_vec() };
    let Ok(exc_len) = r.u2() else { return info.to_vec() };
    let Ok(exc_bytes) = r.bytes(exc_len as usize * 8) else { return info.to_vec() };
    let Ok(attr_count) = r.u2() else { return info.to_vec() };
    let mut out = Vec::with_capacity(info.len());
    out.extend_from_slice(&max_stack.to_be_bytes());
    out.extend_from_slice(&max_locals.to_be_bytes());
    out.extend_from_slice(&(code_len).to_be_bytes());
    out.extend_from_slice(code);
    out.extend_from_slice(&exc_len.to_be_bytes());
    out.extend_from_slice(exc_bytes);
    let mut keep: Vec<(u16, &[u8])> = Vec::new();
    for _ in 0..attr_count {
        let Ok(name_index) = r.u2() else { break };
        let Ok(len) = r.u4() else { break };
        let Ok(attr_info) = r.bytes(len as usize) else { break };
        let name = match cp.get(name_index as usize) {
            Some(Cp::Utf8(v)) => v.as_slice(),
            _ => b"",
        };
        let debug_attr = name == b"LineNumberTable"
            || name == b"LocalVariableTable"
            || name == b"LocalVariableTypeTable";
        let drop = (strip_debug && debug_attr)
            || (strip_names && (debug_attr || name == b"MethodParameters"));
        if !drop {
            keep.push((name_index, attr_info));
        }
    }
    out.extend_from_slice(&(keep.len() as u16).to_be_bytes());
    for (name_index, attr_info) in keep {
        out.extend_from_slice(&name_index.to_be_bytes());
        out.extend_from_slice(&(attr_info.len() as u32).to_be_bytes());
        out.extend_from_slice(attr_info);
    }
    out
}

fn rewrite_record_attr(
    cf: &mut ClassFile,
    pool: &mut Utf8Pool,
    info: &[u8],
    class_map: &HashMap<Vec<u8>, Vec<u8>>,
    field_map: &HashMap<(Vec<u8>, Vec<u8>), Vec<u8>>,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(info);
    let Ok(count) = r.u2() else { return None };
    let mut comps = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let Ok(mut name_index) = r.u2() else { return None };
        let Ok(mut desc_index) = r.u2() else { return None };
        let Ok(attr_count) = r.u2() else { return None };
        let mut attrs = Vec::with_capacity(attr_count as usize);
        for _ in 0..attr_count {
            let Ok(name) = r.u2() else { return None };
            let Ok(len) = r.u4() else { return None };
            let Ok(bytes) = r.bytes(len as usize) else { return None };
            attrs.push(Attribute { name_index: name, info: bytes.to_vec() });
        }
        let old_name = cf.cp_utf8(name_index).unwrap_or(b"").to_vec();
        let old_desc = cf.cp_utf8(desc_index).unwrap_or(b"").to_vec();
        if let Some(new_name) = field_map.get(&(old_name, old_desc)) {
            if let Ok(idx) = pool.get(cf, new_name) {
                name_index = idx;
            }
        }
        if rewrite_desc_index(cf, pool, &mut desc_index, class_map).is_err() {
            return None;
        }
        comps.push((name_index, desc_index, attrs));
    }
    let mut out = Vec::with_capacity(info.len());
    out.extend_from_slice(&(comps.len() as u16).to_be_bytes());
    for (n, d, attrs) in comps {
        out.extend_from_slice(&n.to_be_bytes());
        out.extend_from_slice(&d.to_be_bytes());
        out.extend_from_slice(&(attrs.len() as u16).to_be_bytes());
        for a in attrs {
            out.extend_from_slice(&a.name_index.to_be_bytes());
            out.extend_from_slice(&(a.info.len() as u32).to_be_bytes());
            out.extend_from_slice(&a.info);
        }
    }
    Some(out)
}

fn rewrite_class_file(
    cf: &mut ClassFile,
    opts: &ObfuscateOptions,
    class_map: &HashMap<Vec<u8>, Vec<u8>>,
    field_map: &HashMap<(Vec<u8>, Vec<u8>), Vec<u8>>,
    method_map: &HashMap<(Vec<u8>, Vec<u8>), Vec<u8>>,
    owned_classes: &HashSet<Vec<u8>>,
    original_methods: &mut HashMap<(Vec<u8>, Vec<u8>), Vec<u8>>,
) -> Result<(), String> {
    let mut pool = Utf8Pool::new(cf);
    let orig_class = cf.class_name().unwrap_or(b"").to_vec();
    let new_class = class_map.get(&orig_class).cloned().unwrap_or(orig_class);
    let strip_debug = opts.strip_debug;
    let strip_names = opts.classes || opts.fields || opts.methods;

    let cp_len = cf.cp.len();
    for i in 1..cp_len {
        if matches!(cf.cp[i], Cp::Class(_)) && !class_map.is_empty() {
            rewrite_class_index(cf, &mut pool, i as u16, class_map)?;
        }
    }

    for fi in 0..cf.fields.len() {
        let (name_idx, desc_idx) = (cf.fields[fi].name_index, cf.fields[fi].descriptor_index);
        let old_name = cf.cp_utf8(name_idx).unwrap_or(b"").to_vec();
        let old_desc = cf.cp_utf8(desc_idx).unwrap_or(b"").to_vec();
        if let Some(new_name) = field_map.get(&(old_name, old_desc)) {
            cf.fields[fi].name_index = pool.get(cf, new_name)?;
        }
        let mut desc_idx = cf.fields[fi].descriptor_index;
        rewrite_desc_index(cf, &mut pool, &mut desc_idx, class_map)?;
        cf.fields[fi].descriptor_index = desc_idx;
    }
    for mi in 0..cf.methods.len() {
        let (name_idx, desc_idx) = (cf.methods[mi].name_index, cf.methods[mi].descriptor_index);
        let old_name = cf.cp_utf8(name_idx).unwrap_or(b"").to_vec();
        let old_desc = cf.cp_utf8(desc_idx).unwrap_or(b"").to_vec();
        if let Some(new_name) = method_map.get(&(old_name.clone(), old_desc)) {
            cf.methods[mi].name_index = pool.get(cf, new_name)?;
            original_methods.insert((new_class.clone(), new_name.clone()), old_name);
        }
        let mut desc_idx = cf.methods[mi].descriptor_index;
        rewrite_desc_index(cf, &mut pool, &mut desc_idx, class_map)?;
        cf.methods[mi].descriptor_index = desc_idx;
    }

    let cp_len = cf.cp.len();
    for i in 1..cp_len {
        let (owner_idx, nat_idx, is_field) = match cf.cp[i].clone() {
            Cp::Fieldref(c, n) => (c, n, true),
            Cp::Methodref(c, n) | Cp::InterfaceMethodref(c, n) => (c, n, false),
            _ => continue,
        };
        let owner = cp_class_utf8(cf, owner_idx);
        let owned = owner.as_ref().map_or(false, |o| owned_classes.contains(o));
        let Some((name, desc)) = cp_name_and_type_owned(cf, nat_idx) else { continue };
        let new_name = if owned {
            let map = if is_field { field_map } else { method_map };
            map.get(&(name.clone(), desc.clone())).cloned()
        } else {
            None
        };
        let new_desc = rewrite_descriptor(&desc, class_map);
        if new_name.is_none() && new_desc.is_none() {
            continue;
        }
        let name_idx = match new_name {
            Some(n) => pool.get(cf, &n)?,
            None => match cf.cp.get(nat_idx as usize) {
                Some(Cp::NameAndType(n, _)) => *n,
                _ => continue,
            },
        };
        let desc_idx = match new_desc {
            Some(d) => pool.get(cf, &d)?,
            None => match cf.cp.get(nat_idx as usize) {
                Some(Cp::NameAndType(_, d)) => *d,
                _ => continue,
            },
        };
        if cf.cp.len() >= u16::MAX as usize {
            return Err("constant pool overflow while obfuscating".to_string());
        }
        let new_nat = cf.cp.len() as u16;
        cf.cp.push(Cp::NameAndType(name_idx, desc_idx));
        cf.cp[i] = if is_field {
            Cp::Fieldref(owner_idx, new_nat)
        } else {
            let mref = cf.cp[i].clone();
            if matches!(mref, Cp::Methodref(_, _)) {
                Cp::Methodref(owner_idx, new_nat)
            } else {
                Cp::InterfaceMethodref(owner_idx, new_nat)
            }
        };
    }

    let cp_len = cf.cp.len();
    for i in 1..cp_len {
        match cf.cp[i].clone() {
            Cp::MethodType(mut d) => {
                rewrite_desc_index(cf, &mut pool, &mut d, class_map)?;
                cf.cp[i] = Cp::MethodType(d);
            }
            Cp::InvokeDynamic(_, nat) | Cp::Dynamic(_, nat) => {
                let mut desc = match cf.cp.get(nat as usize) {
                    Some(Cp::NameAndType(_, d)) => *d,
                    _ => continue,
                };
                rewrite_desc_index(cf, &mut pool, &mut desc, class_map)?;
                if let Some(Cp::NameAndType(_, d)) = cf.cp.get_mut(nat as usize) {
                    *d = desc;
                }
            }
            _ => {}
        }
    }

    if strip_debug || strip_names {
        filter_attributes(&cf.cp, &mut cf.attributes, strip_names);
        for fi in 0..cf.fields.len() {
            filter_attributes(&cf.cp, &mut cf.fields[fi].attributes, strip_names);
        }
        for mi in 0..cf.methods.len() {
            filter_attributes(&cf.cp, &mut cf.methods[mi].attributes, strip_names);
        }
        for ai in 0..cf.attributes.len() {
            let name = cf.cp_utf8(cf.attributes[ai].name_index).unwrap_or(b"").to_vec();
            if name == b"BootstrapMethods" && !class_map.is_empty() {
                let info = cf.attributes[ai].info.clone();
                cf.attributes[ai].info = rewrite_bootstrap_methods(cf, &mut pool, &info, class_map)?;
            }
        }
        for mi in 0..cf.methods.len() {
            for ai in 0..cf.methods[mi].attributes.len() {
                let name = cf
                    .cp_utf8(cf.methods[mi].attributes[ai].name_index)
                    .unwrap_or(b"")
                    .to_vec();
                if name == b"Code" {
                    let info = cf.methods[mi].attributes[ai].info.clone();
                    cf.methods[mi].attributes[ai].info =
                        filter_code_attrs(&cf.cp, &info, strip_debug, strip_names);
                }
            }
        }
    }
    if strip_names && !field_map.is_empty() {
        for ai in 0..cf.attributes.len() {
            let name = cf.cp_utf8(cf.attributes[ai].name_index).unwrap_or(b"").to_vec();
            if name == b"Record" {
                let info = cf.attributes[ai].info.clone();
                if let Some(new_info) = rewrite_record_attr(cf, &mut pool, &info, class_map, field_map) {
                    cf.attributes[ai].info = new_info;
                }
            }
        }
    }
    compact_constant_pool(cf);
    Ok(())
}

fn rewrite_bootstrap_methods(
    cf: &mut ClassFile,
    pool: &mut Utf8Pool,
    info: &[u8],
    class_map: &HashMap<Vec<u8>, Vec<u8>>,
) -> Result<Vec<u8>, String> {
    let mut r = Reader::new(info);
    let Ok(count) = r.u2() else { return Ok(info.to_vec()) };
    let mut out = Vec::with_capacity(info.len());
    out.extend_from_slice(&count.to_be_bytes());
    for _ in 0..count {
        let Ok(mh) = r.u2() else { return Ok(info.to_vec()) };
        let Ok(nargs) = r.u2() else { return Ok(info.to_vec()) };
        out.extend_from_slice(&mh.to_be_bytes());
        out.extend_from_slice(&nargs.to_be_bytes());
        for _ in 0..nargs {
            let Ok(arg) = r.u2() else { return Ok(info.to_vec()) };
            let mut new_arg = arg;
            match cf.cp.get(arg as usize) {
                Some(Cp::MethodType(mut d)) => {
                    rewrite_desc_index(cf, pool, &mut d, class_map)?;
                    if cf.cp.len() >= u16::MAX as usize {
                        return Err("constant pool overflow while obfuscating".to_string());
                    }
                    new_arg = cf.cp.len() as u16;
                    cf.cp.push(Cp::MethodType(d));
                }
                Some(Cp::String(s)) => {
                    let v = match cf.cp.get(*s as usize) {
                        Some(Cp::Utf8(v)) => v.clone(),
                        _ => Vec::new(),
                    };
                    if let Some(new_desc) = rewrite_descriptor(&v, class_map) {
                        let ni = pool.get(cf, &new_desc)?;
                        if cf.cp.len() >= u16::MAX as usize {
                            return Err("constant pool overflow while obfuscating".to_string());
                        }
                        new_arg = cf.cp.len() as u16;
                        cf.cp.push(Cp::String(ni));
                    }
                }
                _ => {}
            }
            out.extend_from_slice(&new_arg.to_be_bytes());
        }
    }
    Ok(out)
}

type CpVisitor<'a> = dyn FnMut(&mut u16) + 'a;

fn visit_element_value(r: &mut Reader, f: &mut CpVisitor<'_>) -> bool {
    let Ok(tag) = r.u1() else { return false };
    match tag {
        b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b's' => {
            let Ok(mut idx) = r.u2() else { return false };
            f(&mut idx);
            true
        }
        b'e' => {
            let Ok(mut t) = r.u2() else { return false };
            let Ok(mut c) = r.u2() else { return false };
            f(&mut t);
            f(&mut c);
            true
        }
        b'c' => {
            let Ok(mut idx) = r.u2() else { return false };
            f(&mut idx);
            true
        }
        b'@' => visit_annotation(r, f),
        b'[' => {
            let Ok(count) = r.u2() else { return false };
            for _ in 0..count {
                if !visit_element_value(r, f) {
                    return false;
                }
            }
            true
        }
        _ => false,
    }
}

fn visit_annotation(r: &mut Reader, f: &mut CpVisitor<'_>) -> bool {
    let Ok(mut type_idx) = r.u2() else { return false };
    let Ok(pairs) = r.u2() else { return false };
    f(&mut type_idx);
    for _ in 0..pairs {
        let Ok(mut name_idx) = r.u2() else { return false };
        f(&mut name_idx);
        if !visit_element_value(r, f) {
            return false;
        }
    }
    true
}

fn visit_attr(cp: &[Cp], attr: &mut Attribute, f: &mut CpVisitor<'_>) -> bool {
    let Some(Cp::Utf8(name)) = cp.get(attr.name_index as usize) else {
        return false;
    };
    let name = name.clone();
    f(&mut attr.name_index);
    let info = attr.info.clone();
    let mut r = Reader::new(&info);
    match name.as_slice() {
        b"Code" => {
            let Ok(max_stack) = r.u2() else { return false };
            let Ok(max_locals) = r.u2() else { return false };
            let Ok(code_len) = r.u4() else { return false };
            let Ok(code_bytes) = r.bytes(code_len as usize) else { return false };
            let mut code = code_bytes.to_vec();
            let Ok(insns) = decode(&code) else { return false };
            for insn in &insns {
                match insn.kind {
                    InsnKind::U8(idx) if insn.op == 0x12 => {
                        let mut cidx = idx as u16;
                        f(&mut cidx);
                        if insn.pc + 1 < code.len() {
                            code[insn.pc + 1] = cidx as u8;
                        }
                    }
                    InsnKind::U16(mut idx)
                        if matches!(insn.op, 0x13 | 0x14 | 0xb2..=0xb8 | 0xbb | 0xbd | 0xc0 | 0xc1) =>
                    {
                        f(&mut idx);
                        if insn.pc + 3 <= code.len() {
                            code[insn.pc + 1..insn.pc + 3].copy_from_slice(&idx.to_be_bytes());
                        }
                    }
                    InsnKind::InvokeInterface { mut index }
                    | InsnKind::InvokeDynamic { mut index }
                    | InsnKind::MultiANewArray { mut index, .. } => {
                        f(&mut index);
                        if insn.pc + 3 <= code.len() {
                            code[insn.pc + 1..insn.pc + 3].copy_from_slice(&index.to_be_bytes());
                        }
                    }
                    _ => {}
                }
            }
            let Ok(exc_len) = r.u2() else { return false };
            let mut exc = Vec::with_capacity(exc_len as usize * 8);
            for _ in 0..exc_len {
                let Ok(a) = r.u2() else { return false };
                let Ok(b) = r.u2() else { return false };
                let Ok(mut c) = r.u2() else { return false };
                f(&mut c);
                exc.extend_from_slice(&a.to_be_bytes());
                exc.extend_from_slice(&b.to_be_bytes());
                exc.extend_from_slice(&c.to_be_bytes());
            }
            let Ok(attr_count) = r.u2() else { return false };
            let mut nested = Vec::new();
            for _ in 0..attr_count {
                let Ok(mut ni) = r.u2() else { return false };
                let Ok(len) = r.u4() else { return false };
                let Ok(bytes) = r.bytes(len as usize) else { return false };
                let mut a = Attribute { name_index: ni, info: bytes.to_vec() };
                if !visit_attr(cp, &mut a, f) {
                    return false;
                }
                ni = a.name_index;
                nested.push((ni, a.info));
            }
            let mut out = Vec::with_capacity(info.len());
            out.extend_from_slice(&max_stack.to_be_bytes());
            out.extend_from_slice(&max_locals.to_be_bytes());
            out.extend_from_slice(&code_len.to_be_bytes());
            out.extend_from_slice(&code);
            out.extend_from_slice(&exc_len.to_be_bytes());
            out.extend_from_slice(&exc);
            out.extend_from_slice(&(nested.len() as u16).to_be_bytes());
            for (ni, bytes) in nested {
                out.extend_from_slice(&ni.to_be_bytes());
                out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
                out.extend_from_slice(&bytes);
            }
            attr.info = out;
            true
        }
        b"BootstrapMethods" => {
            let Ok(count) = r.u2() else { return false };
            let mut out = Vec::with_capacity(info.len());
            out.extend_from_slice(&count.to_be_bytes());
            for _ in 0..count {
                let Ok(mut mh) = r.u2() else { return false };
                let Ok(args) = r.u2() else { return false };
                f(&mut mh);
                out.extend_from_slice(&mh.to_be_bytes());
                out.extend_from_slice(&args.to_be_bytes());
                for _ in 0..args {
                    let Ok(mut arg) = r.u2() else { return false };
                    f(&mut arg);
                    out.extend_from_slice(&arg.to_be_bytes());
                }
            }
            attr.info = out;
            true
        }
        b"Record" => {
            let Ok(count) = r.u2() else { return false };
            let mut out = Vec::with_capacity(info.len());
            out.extend_from_slice(&count.to_be_bytes());
            for _ in 0..count {
                let Ok(mut ni) = r.u2() else { return false };
                let Ok(mut di) = r.u2() else { return false };
                f(&mut ni);
                f(&mut di);
                let Ok(attr_count) = r.u2() else { return false };
                out.extend_from_slice(&ni.to_be_bytes());
                out.extend_from_slice(&di.to_be_bytes());
                out.extend_from_slice(&attr_count.to_be_bytes());
                for _ in 0..attr_count {
                    let Ok(mut ani) = r.u2() else { return false };
                    let Ok(len) = r.u4() else { return false };
                    let Ok(bytes) = r.bytes(len as usize) else { return false };
                    let mut a = Attribute { name_index: ani, info: bytes.to_vec() };
                    if !visit_attr(cp, &mut a, f) {
                        return false;
                    }
                    ani = a.name_index;
                    out.extend_from_slice(&ani.to_be_bytes());
                    out.extend_from_slice(&(a.info.len() as u32).to_be_bytes());
                    out.extend_from_slice(&a.info);
                }
            }
            attr.info = out;
            true
        }
        b"InnerClasses" => {
            let Ok(count) = r.u2() else { return false };
            let mut out = Vec::with_capacity(info.len());
            out.extend_from_slice(&count.to_be_bytes());
            for _ in 0..count {
                for _ in 0..3 {
                    let Ok(mut idx) = r.u2() else { return false };
                    f(&mut idx);
                    out.extend_from_slice(&idx.to_be_bytes());
                }
                let Ok(flags) = r.u2() else { return false };
                out.extend_from_slice(&flags.to_be_bytes());
            }
            attr.info = out;
            true
        }
        b"EnclosingMethod" | b"ConstantValue" | b"SourceFile" | b"Signature" | b"NestHost" => {
            let Ok(mut idx) = r.u2() else { return false };
            f(&mut idx);
            attr.info = idx.to_be_bytes().to_vec();
            true
        }
        b"NestMembers" | b"PermittedSubclasses" | b"Exceptions" => {
            let Ok(count) = r.u2() else { return false };
            let mut out = Vec::with_capacity(info.len());
            out.extend_from_slice(&count.to_be_bytes());
            for _ in 0..count {
                let Ok(mut idx) = r.u2() else { return false };
                f(&mut idx);
                out.extend_from_slice(&idx.to_be_bytes());
            }
            attr.info = out;
            true
        }
        b"MethodParameters" => {
            let Ok(count) = r.u1() else { return false };
            let mut out = Vec::with_capacity(info.len());
            out.push(count);
            for _ in 0..count {
                let Ok(mut idx) = r.u2() else { return false };
                let Ok(flags) = r.u2() else { return false };
                f(&mut idx);
                out.extend_from_slice(&idx.to_be_bytes());
                out.extend_from_slice(&flags.to_be_bytes());
            }
            attr.info = out;
            true
        }
        b"LocalVariableTable" | b"LocalVariableTypeTable" => {
            let Ok(count) = r.u2() else { return false };
            let mut out = Vec::with_capacity(info.len());
            out.extend_from_slice(&count.to_be_bytes());
            for _ in 0..count {
                let Ok(a) = r.u2() else { return false };
                let Ok(b) = r.u2() else { return false };
                let Ok(mut ni) = r.u2() else { return false };
                let Ok(mut di) = r.u2() else { return false };
                let Ok(e) = r.u2() else { return false };
                f(&mut ni);
                f(&mut di);
                out.extend_from_slice(&a.to_be_bytes());
                out.extend_from_slice(&b.to_be_bytes());
                out.extend_from_slice(&ni.to_be_bytes());
                out.extend_from_slice(&di.to_be_bytes());
                out.extend_from_slice(&e.to_be_bytes());
            }
            attr.info = out;
            true
        }
        b"StackMapTable" | b"Deprecated" | b"Synthetic" | b"SourceDebugExtension" => true,
        b"RuntimeVisibleAnnotations" | b"RuntimeInvisibleAnnotations" => {
            let Ok(count) = r.u2() else { return false };
            let mut out = Vec::with_capacity(info.len());
            out.extend_from_slice(&count.to_be_bytes());
            for _ in 0..count {
                let start = r.pos();
                if !visit_annotation(&mut r, f) {
                    return false;
                }
                out.extend_from_slice(&info[start..r.pos()]);
            }
            attr.info = out;
            true
        }
        b"RuntimeVisibleParameterAnnotations" | b"RuntimeInvisibleParameterAnnotations" => {
            let Ok(params) = r.u1() else { return false };
            let mut out = Vec::with_capacity(info.len());
            out.push(params);
            for _ in 0..params {
                let Ok(count) = r.u2() else { return false };
                out.extend_from_slice(&count.to_be_bytes());
                for _ in 0..count {
                    let start = r.pos();
                    if !visit_annotation(&mut r, f) {
                        return false;
                    }
                    out.extend_from_slice(&info[start..r.pos()]);
                }
            }
            attr.info = out;
            true
        }
        b"AnnotationDefault" => {
            let start = r.pos();
            if !visit_element_value(&mut r, f) {
                return false;
            }
            attr.info = info[start..r.pos()].to_vec();
            true
        }
        _ => false,
    }
}

fn cp_children(cp: &Cp) -> Vec<u16> {
    match cp {
        Cp::Class(n) | Cp::String(n) | Cp::MethodType(n) => vec![*n],
        Cp::Fieldref(c, n)
        | Cp::Methodref(c, n)
        | Cp::InterfaceMethodref(c, n)
        | Cp::InvokeDynamic(c, n)
        | Cp::Dynamic(c, n) => vec![*c, *n],
        Cp::NameAndType(n, d) => vec![*n, *d],
        Cp::MethodHandle(_, r) => vec![*r],
        _ => Vec::new(),
    }
}

fn compact_constant_pool(cf: &mut ClassFile) {
    let mut used = vec![false; cf.cp.len()];
    let mut mark = |idx: &mut u16| {
        if (*idx as usize) < used.len() {
            used[*idx as usize] = true;
        }
    };
    mark(&mut cf.this_class);
    if cf.super_class != 0 {
        mark(&mut cf.super_class);
    }
    for iface in &mut cf.interfaces {
        mark(iface);
    }
    for a in &mut cf.attributes {
        if !visit_attr(&cf.cp, a, &mut mark) {
            return;
        }
    }
    for f in &mut cf.fields {
        mark(&mut f.name_index);
        mark(&mut f.descriptor_index);
        for a in &mut f.attributes {
            if !visit_attr(&cf.cp, a, &mut mark) {
                return;
            }
        }
    }
    for m in &mut cf.methods {
        mark(&mut m.name_index);
        mark(&mut m.descriptor_index);
        for a in &mut m.attributes {
            if !visit_attr(&cf.cp, a, &mut mark) {
                return;
            }
        }
    }
    loop {
        let mut changed = false;
        for i in 1..cf.cp.len() {
            if !used[i] {
                continue;
            }
            for c in cp_children(&cf.cp[i]) {
                if (c as usize) < used.len() && !used[c as usize] {
                    used[c as usize] = true;
                    changed = true;
                }
            }
            if matches!(cf.cp[i], Cp::Long(_) | Cp::Double(_)) && i + 1 < used.len() {
                used[i + 1] = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut map = vec![0u16; cf.cp.len()];
    let mut new_cp = vec![Cp::Unused];
    for i in 1..cf.cp.len() {
        if !used[i] {
            continue;
        }
        map[i] = new_cp.len() as u16;
        let mut entry = cf.cp[i].clone();
        if let Cp::Long(_) | Cp::Double(_) = entry {
            new_cp.push(entry);
            new_cp.push(Cp::Unused);
            continue;
        }
        for child in cp_children_mut(&mut entry) {
            let old = *child as usize;
            *child = map.get(old).copied().unwrap_or(0);
        }
        new_cp.push(entry);
    }
    for (i, &m) in map.iter().enumerate().skip(1) {
        if used[i] && m == 0 {
            eprintln!("compact_constant_pool: used #{} ({:?}) unmapped", i, cf.cp[i]);
        }
    }
    let mut remap = |idx: &mut u16| {
        *idx = map.get(*idx as usize).copied().unwrap_or(0);
    };
    remap(&mut cf.this_class);
    if cf.super_class != 0 {
        remap(&mut cf.super_class);
    }
    for iface in &mut cf.interfaces {
        remap(iface);
    }
    for f in &mut cf.fields {
        remap(&mut f.name_index);
        remap(&mut f.descriptor_index);
        for a in &mut f.attributes {
            visit_attr(&new_cp, a, &mut remap);
        }
    }
    for m in &mut cf.methods {
        remap(&mut m.name_index);
        remap(&mut m.descriptor_index);
        for a in &mut m.attributes {
            visit_attr(&new_cp, a, &mut remap);
        }
    }
    for a in &mut cf.attributes {
        visit_attr(&new_cp, a, &mut remap);
    }
    cf.cp = new_cp;
}

fn cp_children_mut(cp: &mut Cp) -> Vec<&mut u16> {
    match cp {
        Cp::Class(n) | Cp::String(n) | Cp::MethodType(n) => vec![n],
        Cp::Fieldref(c, n)
        | Cp::Methodref(c, n)
        | Cp::InterfaceMethodref(c, n)
        | Cp::InvokeDynamic(c, n)
        | Cp::Dynamic(c, n) => vec![c, n],
        Cp::NameAndType(n, d) => vec![n, d],
        Cp::MethodHandle(_, r) => vec![r],
        _ => Vec::new(),
    }
}

fn rewrite_manifest_main(data: &[u8], new_main: &str) -> Option<Vec<u8>> {
    let text = String::from_utf8_lossy(data);
    let mut found = false;
    let mut out = String::new();
    let mut lines = text.lines().peekable();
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
    if found { Some(out.into_bytes()) } else { None }
}

pub fn obfuscate_jar(
    entries: &mut Vec<(String, Vec<u8>)>,
    opts: &ObfuscateOptions,
) -> Result<ObfuscationResult, String> {
    let mut result = ObfuscationResult {
        original_names: HashMap::new(),
        original_methods: HashMap::new(),
        main_class: None,
    };
    if !opts.any() {
        return Ok(result);
    }
    let original_main = entries
        .iter()
        .find(|(name, _)| name == "META-INF/MANIFEST.MF")
        .and_then(|(_, data)| {
            let text = String::from_utf8_lossy(data);
            text.lines().find_map(|l| {
                if l.len() >= 11 && l[..11].eq_ignore_ascii_case("Main-Class:") {
                    Some(l[11..].trim().to_string())
                } else {
                    None
                }
            })
        });

    let mut parsed: Vec<Option<ClassFile>> = entries
        .iter()
        .map(|(name, data)| {
            if name.ends_with(".class") && !name.ends_with("module-info.class") {
                ClassFile::parse(data).ok()
            } else {
                None
            }
        })
        .collect();

    let mut owned_classes: HashSet<Vec<u8>> = HashSet::new();
    let mut defined_fields: HashSet<(Vec<u8>, Vec<u8>)> = HashSet::new();
    let mut defined_methods: HashSet<(Vec<u8>, Vec<u8>)> = HashSet::new();
    let mut external_methods: HashSet<(Vec<u8>, Vec<u8>)> = HashSet::new();

    for cf in parsed.iter().flatten() {
        if let Ok(name) = cf.class_name() {
            owned_classes.insert(name.to_vec());
        }
    }
    for cf in parsed.iter().flatten() {
        for f in &cf.fields {
            if let (Ok(n), Ok(d)) = (cf.member_name(f), cf.member_desc(f)) {
                defined_fields.insert((n.to_vec(), d.to_vec()));
            }
        }
        for m in &cf.methods {
            if let (Ok(n), Ok(d)) = (cf.member_name(m), cf.member_desc(m)) {
                defined_methods.insert((n.to_vec(), d.to_vec()));
            }
        }
        for cp in cf.cp.iter().skip(1) {
            let (owner_idx, nat_idx) = match cp {
                Cp::Methodref(c, n) | Cp::InterfaceMethodref(c, n) => (*c, *n),
                _ => continue,
            };
            let owner = cp_class_utf8(cf, owner_idx);
            if owner.as_ref().map_or(false, |o| owned_classes.contains(o)) {
                continue;
            }
            if let Some((n, d)) = cp_name_and_type_owned(cf, nat_idx) {
                external_methods.insert((n, d));
            }
        }
    }

    let mut state = random_state();
    let mut class_map: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    if opts.classes {
        let mut pool = two_letter_pool(&mut state);
        let mut names: Vec<Vec<u8>> = owned_classes.iter().cloned().collect();
        names.sort();
        for name in names {
            if let Some(new) = pool.pop() {
                class_map.insert(name.clone(), new.clone());
                result.original_names.insert(new, name);
            } else {
                return Err("too many classes for two-letter obfuscation".to_string());
            }
        }
    }

    let mut field_map: HashMap<(Vec<u8>, Vec<u8>), Vec<u8>> = HashMap::new();
    if opts.fields {
        let mut pool = two_letter_pool(&mut state);
        let mut names: Vec<(Vec<u8>, Vec<u8>)> = defined_fields.iter().cloned().collect();
        names.sort();
        for key in names {
            if let Some(new) = pool.pop() {
                field_map.insert(key, new);
            } else {
                return Err("too many fields for two-letter obfuscation".to_string());
            }
        }
    }

    let mut method_map: HashMap<(Vec<u8>, Vec<u8>), Vec<u8>> = HashMap::new();
    if opts.methods {
        let mut pool = two_letter_pool(&mut state);
        let mut names: Vec<(Vec<u8>, Vec<u8>)> = defined_methods
            .iter()
            .filter(|(n, _)| !METHOD_SKIP.contains(&n.as_slice()))
            .filter(|k| !external_methods.contains(*k))
            .cloned()
            .collect();
        names.sort();
        for key in names {
            if let Some(new) = pool.pop() {
                method_map.insert(key, new);
            } else {
                return Err("too many methods for two-letter obfuscation".to_string());
            }
        }
    }

    let owned_after: HashSet<Vec<u8>> = if opts.classes && !class_map.is_empty() {
        class_map.values().cloned().collect()
    } else {
        owned_classes.clone()
    };
    for (i, cf) in parsed.iter_mut().enumerate() {
        if let Some(cf) = cf {
            rewrite_class_file(
                cf,
                opts,
                &class_map,
                &field_map,
                &method_map,
                &owned_after,
                &mut result.original_methods,
            )?;
            entries[i].1 = cf.to_bytes();
        }
    }

    if opts.classes {
        for (name, _) in entries.iter_mut() {
            if name.ends_with(".class") && !name.ends_with("module-info.class") {
                let internal = name.trim_end_matches(".class").trim_start_matches('/');
                if let Some(new) = class_map.get(internal.as_bytes()) {
                    *name = format!("{}.class", String::from_utf8_lossy(new));
                }
            }
        }
        if let Some(main) = &original_main {
            let internal = main.replace('.', "/");
            if let Some(new) = class_map.get(internal.as_bytes()) {
                let dotted = String::from_utf8_lossy(new).replace('/', ".");
                result.main_class = Some(dotted.clone());
                if let Some((_, data)) = entries.iter_mut().find(|(n, _)| n == "META-INF/MANIFEST.MF") {
                    if let Some(rewritten) = rewrite_manifest_main(data, &dotted) {
                        *data = rewritten;
                    }
                }
            }
        }
    } else {
        result.main_class = original_main;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_letter_pool_excludes_reserved_words() {
        let mut state = 12345u64;
        let pool = two_letter_pool(&mut state);
        assert_eq!(pool.len(), 52 * 52 - 2);
        assert!(pool.iter().all(|n| n.len() == 2));
        assert!(!pool.contains(&b"do".to_vec()));
        assert!(!pool.contains(&b"if".to_vec()));
    }

    #[test]
    fn rewrite_descriptor_replaces_class_names() {
        let mut map = HashMap::new();
        map.insert(b"com/example/Foo".to_vec(), b"ab".to_vec());
        assert_eq!(
            rewrite_descriptor(b"(Lcom/example/Foo;I)Ljava/lang/String;", &map),
            Some(b"(Lab;I)Ljava/lang/String;".to_vec())
        );
        assert_eq!(rewrite_descriptor(b"(I)V", &map), None);
    }
}
