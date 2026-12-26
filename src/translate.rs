use crate::bytecode::{decode, Insn, InsnKind};
use crate::classfile::{
    parse_code_attr, ClassFile, Cp, Member, ACC_ABSTRACT, ACC_NATIVE, ACC_STATIC,
};
use crate::descriptor::{
    hidden_descriptor, parse_field_descriptor, parse_method_descriptor, Kind, MethodDesc,
};
use std::collections::HashMap;
use std::fmt::Write;

pub struct TranslatedFunction {
    pub rust: String,
}

pub struct MethodTranslator<'a> {
    class: &'a ClassFile,
    md: MethodDesc,
    is_static: bool,
    pc_map: HashMap<usize, u32>,
    exceptions: Vec<(u16, u16, u32, Option<Vec<u8>>)>,
    has_handlers: bool,
    exc_state: u32,
    fall_state: u32,
    pc: usize,
    next: u32,
    b: String,
    clinit_guard: Option<String>,
}

pub fn translate_method(
    class: &ClassFile,
    method: &Member,
    clinit_guard: Option<&str>,
) -> Result<TranslatedFunction, String> {
    if method.access_flags & (ACC_ABSTRACT | ACC_NATIVE) != 0 {
        return Err("abstract or native".to_string());
    }
    let mname = class.member_name(method)?;
    if mname == b"<init>" {
        return Err("constructor".to_string());
    }
    let name = mname.to_vec();
    let desc = class.member_desc(method)?.to_vec();
    let is_static = method.access_flags & ACC_STATIC != 0;
    translate_body(class, method, &name, &desc, is_static, 0, clinit_guard)
}

pub fn translate_record_method(
    class: &ClassFile,
    method: &Member,
) -> Result<TranslatedFunction, String> {
    let name = class.member_name(method)?;
    let desc = class.member_desc(method)?;
    let kind = match (name, desc) {
        (b"toString", b"()Ljava/lang/String;") => 0,
        (b"hashCode", b"()I") => 1,
        (b"equals", b"(Ljava/lang/Object;)Z") => 2,
        _ => return Err("invokedynamic is not supported".to_string()),
    };
    let comps = class
        .record_components()?
        .ok_or_else(|| "missing Record attribute".to_string())?;
    let mut comp_decls = Vec::with_capacity(comps.len());
    for (cname, cdesc) in &comps {
        let ty = parse_field_descriptor(cdesc)?;
        comp_decls.push(format!(
            "RecordComp {{ name: {}, sig: {}, kind: Kind::{:?} }}",
            cstr_lit(cname),
            cstr_lit(cdesc),
            ty.kind
        ));
    }
    let symbol = jni_symbol(class.class_name()?, name, desc);
    let cls_lit = cstr_lit(class.class_name()?);
    let mut sig = String::from("env: *mut JniEnv, _clazz: jclass");
    if kind == 2 {
        sig.push_str(", _p0: jobject");
    }
    let ret = match kind {
        0 => "jstring",
        1 => "i32",
        _ => "u8",
    };
    let call = match kind {
        0 => format!("j2n_record_to_string(env, _clazz, {}, &comps)", cls_lit),
        1 => format!("j2n_record_hash(env, _clazz, {}, &comps)", cls_lit),
        _ => format!("j2n_record_equals(env, _clazz, _p0, {}, &comps)", cls_lit),
    };
    let mut b = String::new();
    let _ = writeln!(b, "#[no_mangle]");
    let _ = writeln!(b, "pub unsafe extern \"system\" fn {}({}) -> {} {{", symbol, sig, ret);
    let _ = writeln!(b, "    let comps: &[RecordComp] = &[{}];", comp_decls.join(", "));
    let _ = writeln!(b, "    {}", call);
    b.push_str("}\n");
    Ok(TranslatedFunction { rust: b })
}

pub fn translate_constructor_body(
    class: &ClassFile,
    method: &Member,
    helper_name: &str,
    start_pc: usize,
    clinit_guard: Option<&str>,
) -> Result<TranslatedFunction, String> {
    if method.access_flags & (ACC_ABSTRACT | ACC_NATIVE) != 0 {
        return Err("abstract or native".to_string());
    }
    if class.member_name(method)? != b"<init>" {
        return Err("not a constructor".to_string());
    }
    let desc = class.member_desc(method)?.to_vec();
    let helper_desc = hidden_descriptor(class.class_name()?, &desc, false)?;
    translate_body(class, method, helper_name.as_bytes(), &helper_desc, true, start_pc, clinit_guard)
}

pub fn translate_helper_body(
    class: &ClassFile,
    method: &Member,
    helper_name: &str,
    helper_desc: &[u8],
    clinit_guard: Option<&str>,
) -> Result<TranslatedFunction, String> {
    if method.access_flags & (ACC_ABSTRACT | ACC_NATIVE) != 0 {
        return Err("abstract or native".to_string());
    }
    translate_body(class, method, helper_name.as_bytes(), helper_desc, true, 0, clinit_guard)
}

fn push_jni_encoded(out: &mut String, bytes: &[u8]) {
    let mut push = |c: char| {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if c == '/' {
            out.push('_');
        } else if c == '_' {
            out.push_str("_1");
        } else if c == ';' {
            out.push_str("_2");
        } else if c == '[' {
            out.push_str("_3");
        } else {
            let mut buf = [0u16; 2];
            for unit in c.encode_utf16(&mut buf) {
                let _ = write!(out, "_0{:04x}", unit);
            }
        }
    };
    if let Ok(s) = std::str::from_utf8(bytes) {
        for c in s.chars() {
            push(c);
        }
    } else {
        for &b in bytes {
            push(b as char);
        }
    }
}

pub fn jni_symbol(class_name: &[u8], method_name: &[u8], desc: &[u8]) -> String {
    let mut out = String::from("Java_");
    push_jni_encoded(&mut out, class_name);
    out.push('_');
    push_jni_encoded(&mut out, method_name);
    out.push_str("__");
    let args = desc
        .iter()
        .position(|&b| b == b'(')
        .map(|i| &desc[i + 1..])
        .unwrap_or(desc);
    let args = args
        .iter()
        .position(|&b| b == b')')
        .map(|i| &args[..i])
        .unwrap_or(args);
    push_jni_encoded(&mut out, args);
    out
}

fn translate_body(
    class: &ClassFile,
    method: &Member,
    native_name: &[u8],
    native_desc: &[u8],
    is_static: bool,
    start_pc: usize,
    clinit_guard: Option<&str>,
) -> Result<TranslatedFunction, String> {
    let md = parse_method_descriptor(native_desc)?;
    let code = parse_code_attr(class, method)?.ok_or_else(|| "no Code attribute".to_string())?;
    let all_insns = decode(&code.code)?;
    let start_idx = if start_pc == 0 {
        0
    } else {
        all_insns
            .iter()
            .position(|insn| insn.pc == start_pc)
            .ok_or_else(|| format!("start pc {} is not an instruction boundary", start_pc))?
    };
    let insns = &all_insns[start_idx..];
    if insns.is_empty() {
        return Err("empty bytecode range".to_string());
    }
    let symbol = jni_symbol(class.class_name()?, native_name, native_desc);

    let exc_state = insns.len() as u32;
    let fall_state = exc_state + 1;
    let mut pc_map = HashMap::new();
    for (i, insn) in insns.iter().enumerate() {
        pc_map.insert(insn.pc, i as u32);
    }
    let mut exceptions = Vec::new();
    for e in &code.exceptions {
        if (e.end_pc as usize) <= start_pc {
            continue;
        }
        let handler = *pc_map
            .get(&(e.handler_pc as usize))
            .ok_or_else(|| format!("handler pc {} is not an instruction boundary", e.handler_pc))?;
        let catch = if e.catch_type == 0 {
            None
        } else {
            Some(class.cp_class_name(e.catch_type)?.to_vec())
        };
        exceptions.push((
            (e.start_pc as usize).max(start_pc) as u16,
            e.end_pc,
            handler,
            catch,
        ));
    }

    let mut t = MethodTranslator {
        class,
        md,
        is_static,
        pc_map,
        has_handlers: !exceptions.is_empty(),
        exceptions,
        exc_state,
        fall_state,
        pc: 0,
        next: 0,
        b: String::new(),
        clinit_guard: clinit_guard.map(|s| s.to_string()),
    };
    t.gen_function(insns, &code, &symbol)?;
    Ok(TranslatedFunction { rust: t.b })
}

fn cstr_lit(bytes: &[u8]) -> String {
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
    s.push_str("\\0\"");
    s
}

fn byte_lit(bytes: &[u8]) -> String {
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
    s.push_str("\\0\"");
    s
}

fn v_extract(kind: Kind, var: &str) -> String {
    match kind {
        Kind::Long => format!("vl({})", var),
        Kind::Float => format!("vf({})", var),
        Kind::Double => format!("vd({})", var),
        Kind::Ref => format!("vr({})", var),
        _ => format!("vi({})", var),
    }
}

fn jv_ctor(kind: Kind, expr: &str) -> String {
    match kind {
        Kind::Boolean => format!("jv_z(({}) as u8)", expr),
        Kind::Byte => format!("jv_b(({}) as i8)", expr),
        Kind::Char => format!("jv_c(({}) as u16)", expr),
        Kind::Short => format!("jv_s(({}) as i16)", expr),
        Kind::Int => format!("jv_i({})", expr),
        Kind::Long => format!("jv_j({})", expr),
        Kind::Float => format!("jv_f({})", expr),
        Kind::Double => format!("jv_d({})", expr),
        Kind::Ref => format!("jv_l({})", expr),
        Kind::Void => "jv_i(0)".to_string(),
    }
}

impl<'a> MethodTranslator<'a> {
    fn line(&mut self, s: &str) {
        self.b.push_str(s);
        self.b.push('\n');
    }

    fn exc_transition(&mut self, pc: usize) {
        if !self.has_handlers {
            let ret = self.default_return();
            self.b.push_str(ret);
            return;
        }
        let _ = write!(
            self.b,
            "exc_off = {}u32; state = {}u32; continue 'exec;",
            pc, self.exc_state
        );
    }

    fn check_exc(&mut self) {
        self.b.push_str("if exception_check(env) { ");
        let pc = self.pc;
        self.exc_transition(pc);
        self.b.push_str(" }\n");
    }

    fn null_check(&mut self, var: &str) {
        if !self.has_handlers {
            let ret = self.default_return();
            let _ = write!(self.b, "if {}.is_null() {{ throw_npe(env); {} }}\n", var, ret);
            return;
        }
        let _ = write!(
            self.b,
            "if {}.is_null() {{ throw_npe(env); exc_off = {}u32; state = {}u32; continue 'exec; }}\n",
            var, self.pc, self.exc_state
        );
    }

    fn target_state(&self, target: usize) -> Result<u32, String> {
        self.pc_map
            .get(&target)
            .copied()
            .ok_or_else(|| format!("branch target {} is not an instruction boundary", target))
    }

    fn default_return(&self) -> &'static str {
        match self.md.ret.kind {
            Kind::Void => "return;",
            Kind::Ref => "return std::ptr::null_mut();",
            Kind::Float | Kind::Double => "return 0.0;",
            _ => "return 0;",
        }
    }

    fn class_name_of(&self, idx: u16) -> Result<Vec<u8>, String> {
        Ok(self.class.cp_class_name(idx)?.to_vec())
    }

    fn member_of(&self, idx: u16) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>), String> {
        let (c, n, d) = self.class.resolve_member_ref(idx)?;
        Ok((c.to_vec(), n.to_vec(), d.to_vec()))
    }

    fn gen_function(
        &mut self,
        insns: &[Insn],
        code: &crate::classfile::CodeInfo,
        symbol: &str,
    ) -> Result<(), String> {
        let mut sig = String::from("env: *mut JniEnv, _clazz: jclass");
        let mut pidx = 0usize;
        let mut init = String::new();
        let mut slot = 0usize;
        if !self.is_static {
            let _ = writeln!(init, "locals[{}] = V::R(_clazz);", slot);
            slot += 1;
        }
        for ty in &self.md.params {
            let _ = write!(sig, ", _p{}: {}", pidx, ty.kind.native_type());
            let expr = match ty.kind {
                Kind::Long => format!("V::L(_p{} as i64)", pidx),
                Kind::Float => format!("V::F(_p{})", pidx),
                Kind::Double => format!("V::D(_p{})", pidx),
                Kind::Ref => format!("V::R(_p{})", pidx),
                _ => format!("V::I(_p{} as i32)", pidx),
            };
            let _ = writeln!(init, "locals[{}] = {};", slot, expr);
            pidx += 1;
            slot += ty.kind.width();
        }
        let max_locals = (code.max_locals as usize).max(slot).max(1);
        let max_stack = (code.max_stack as usize).max(1);
        let ret_decl = match self.md.ret.kind {
            Kind::Void => String::new(),
            k => format!(" -> {}", k.native_type()),
        };
        let _ = writeln!(
            self.b,
            "#[no_mangle]\npub unsafe extern \"system\" fn {}({}){} {{",
            symbol, sig, ret_decl
        );
        let _ = writeln!(
            self.b,
            "    let mut locals: [V; {}] = [V::I(0); {}];",
            max_locals, max_locals
        );
        let _ = writeln!(
            self.b,
            "    let mut stack: [V; {}] = [V::I(0); {}];",
            max_stack, max_stack
        );
        self.line("    let mut sp: usize = 0;");
        for l in init.lines() {
            let _ = writeln!(self.b, "    {}", l);
        }
        if let Some(guard) = &self.clinit_guard {
            self.line(&format!("    {}(env, _clazz);", guard));
        }

        let mut entry = vec![false; insns.len()];
        entry[0] = true;
        for (i, insn) in insns.iter().enumerate() {
            let is_branch = matches!(
                insn.kind,
                InsnKind::Branch { .. }
                    | InsnKind::TableSwitch { .. }
                    | InsnKind::LookupSwitch { .. }
            );
            if is_branch && i + 1 < insns.len() {
                entry[i + 1] = true;
            }
        }
        for &(_, _, handler, _) in &self.exceptions {
            entry[handler as usize] = true;
        }
        let pc_map = &self.pc_map;
        let mut mark_pc = |pc: usize| {
            if let Some(&idx) = pc_map.get(&pc) {
                entry[idx as usize] = true;
            }
        };
        for insn in insns {
            match &insn.kind {
                InsnKind::Branch { target } => mark_pc(*target),
                InsnKind::TableSwitch { default, targets, .. } => {
                    mark_pc(*default);
                    for t in targets {
                        mark_pc(*t);
                    }
                }
                InsnKind::LookupSwitch { default, pairs } => {
                    mark_pc(*default);
                    for (_, t) in pairs {
                        mark_pc(*t);
                    }
                }
                _ => {}
            }
        }

        let linear = !self.has_handlers && entry.iter().skip(1).all(|e| !*e);
        if linear {
            for (i, insn) in insns.iter().enumerate() {
                self.pc = insn.pc;
                self.next = if i + 1 < insns.len() {
                    (i + 1) as u32
                } else {
                    self.fall_state
                };
                let falls = self.gen_insn(insn)?;
                if !falls {
                    break;
                }
            }
            self.line("}");
            return Ok(());
        }

        self.line("    let mut state: u32 = 0;");
        if self.has_handlers {
            self.line("    let mut exc_off: u32 = 0;");
        }
        self.line("    'exec: loop {");
        self.line("        match state {");

        let mut i = 0usize;
        while i < insns.len() {
            if !entry[i] {
                i += 1;
                continue;
            }
            let _ = writeln!(self.b, "            {}u32 => {{", i);
            loop {
                let insn = &insns[i];
                self.pc = insn.pc;
                self.next = if i + 1 < insns.len() {
                    (i + 1) as u32
                } else {
                    self.fall_state
                };
                let falls = self.gen_insn(insn)?;
                i += 1;
                if !falls || i >= insns.len() || entry[i] {
                    if falls && i < insns.len() {
                        let _ = writeln!(
                            self.b,
                            "                state = {}u32; continue 'exec;",
                            i
                        );
                    } else if falls {
                        let _ = writeln!(
                            self.b,
                            "                state = {}u32; continue 'exec;",
                            self.fall_state
                        );
                    }
                    break;
                }
            }
            self.line("            }");
        }
        if self.has_handlers {
            self.gen_exc_arm();
        }
        let _ = writeln!(self.b, "            {}u32 => {{", self.fall_state);
        let _ = writeln!(self.b, "                {}", self.default_return());
        self.line("            }");
        self.line("            _ => {");
        let _ = writeln!(self.b, "                {}", self.default_return());
        self.line("            }");
        self.line("        }");
        self.line("    }");
        self.line("}");
        Ok(())
    }

    fn gen_exc_arm(&mut self) {
        let _ = writeln!(self.b, "            {}u32 => {{", self.exc_state);
        self.line("                let _ex = exception_occurred(env);");
        self.line("                exception_clear(env);");
        let entries = std::mem::take(&mut self.exceptions);
        for (start, end, handler, catch) in entries {
            let _ = writeln!(
                self.b,
                "                if exc_off >= {}u32 && exc_off < {}u32 {{",
                start, end
            );
            if let Some(cls) = catch {
                let _ = writeln!(
                    self.b,
                    "                    if jni_catch_matches(env, _ex, {}) {{",
                    cstr_lit(&cls)
                );
                let _ = writeln!(
                    self.b,
                    "                        stack[0] = V::R(_ex); sp = 1; state = {}u32; continue 'exec;",
                    handler
                );
                self.line("                    }");
            } else {
                let _ = writeln!(
                    self.b,
                    "                    stack[0] = V::R(_ex); sp = 1; state = {}u32; continue 'exec;",
                    handler
                );
            }
            self.line("                }");
        }
        self.line("                throw_obj(env, _ex);");
        let _ = writeln!(self.b, "                {}", self.default_return());
        self.line("            }");
    }

    fn local_idx(&self, insn: &Insn) -> Result<usize, String> {
        match insn.kind {
            InsnKind::Local { idx } => Ok(idx as usize),
            _ => Err("expected local variable operand".to_string()),
        }
    }

    fn gen_insn(&mut self, insn: &Insn) -> Result<bool, String> {
        let op = insn.op;
        match op {
            0x00 => {}
            0x01 => self.line("push_v(&mut stack, &mut sp, V::R(null_mut()));"),
            0x02..=0x08 => {
                let v = op as i32 - 3;
                let _ = writeln!(self.b, "push_v(&mut stack, &mut sp, V::I({}));", v);
            }
            0x09 | 0x0a => {
                let v = (op - 0x09) as i64;
                let _ = writeln!(self.b, "push_v(&mut stack, &mut sp, V::L({}i64));", v);
            }
            0x0b..=0x0d => {
                let v = match op {
                    0x0b => "0.0f32",
                    0x0c => "1.0f32",
                    _ => "2.0f32",
                };
                let _ = writeln!(self.b, "push_v(&mut stack, &mut sp, V::F({}));", v);
            }
            0x0e | 0x0f => {
                let v = if op == 0x0e { "0.0f64" } else { "1.0f64" };
                let _ = writeln!(self.b, "push_v(&mut stack, &mut sp, V::D({}));", v);
            }
            0x10 => {
                let v = match insn.kind {
                    InsnKind::I8(x) => x as i32,
                    _ => return Err("bad bipush".to_string()),
                };
                let _ = writeln!(self.b, "push_v(&mut stack, &mut sp, V::I({}));", v);
            }
            0x11 => {
                let v = match insn.kind {
                    InsnKind::I16(x) => x as i32,
                    _ => return Err("bad sipush".to_string()),
                };
                let _ = writeln!(self.b, "push_v(&mut stack, &mut sp, V::I({}));", v);
            }
            0x12..=0x14 => self.gen_ldc(insn)?,
            0x15..=0x19 | 0x1a..=0x2d => {
                let idx = self.local_idx(insn)?;
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, locals[{}]);",
                    idx
                );
            }
            0x2e..=0x35 => self.gen_array_load(op)?,
            0x36..=0x3a | 0x3b..=0x4e => {
                let idx = self.local_idx(insn)?;
                self.line("let _v = pop_v(&mut stack, &mut sp);");
                let _ = writeln!(self.b, "locals[{}] = _v;", idx);
            }
            0x4f..=0x56 => self.gen_array_store(op)?,
            0x57 => {
                self.line("let _ = pop_v(&mut stack, &mut sp);");
            }
            0x58 => self.line("op_pop2(&mut stack, &mut sp);"),
            0x59 => self.line("op_dup(&mut stack, &mut sp);"),
            0x5a => self.line("op_dup_x1(&mut stack, &mut sp);"),
            0x5b => self.line("op_dup_x2(&mut stack, &mut sp);"),
            0x5c => self.line("op_dup2(&mut stack, &mut sp);"),
            0x5d => self.line("op_dup2_x1(&mut stack, &mut sp);"),
            0x5e => self.line("op_dup2_x2(&mut stack, &mut sp);"),
            0x5f => self.line("op_swap(&mut stack, &mut sp);"),
            0x60..=0x83 => self.gen_arith(op)?,
            0x84 => {
                let (idx, delta) = match insn.kind {
                    InsnKind::Iinc { idx, delta } => (idx as usize, delta as i32),
                    _ => return Err("bad iinc".to_string()),
                };
                let _ = writeln!(
                    self.b,
                    "locals[{}] = V::I(vi(locals[{}]).wrapping_add({}i32));",
                    idx, idx, delta
                );
            }
            0x85..=0x93 => self.gen_convert(op),
            0x94..=0x98 => self.gen_compare(op),
            0x99..=0xa6 | 0xc6 | 0xc7 => {
                self.gen_if(insn)?;
                return Ok(false);
            }
            0xa7 | 0xc8 => {
                let target = match insn.kind {
                    InsnKind::Branch { target } => target,
                    _ => return Err("bad goto".to_string()),
                };
                let ts = self.target_state(target)?;
                let _ = writeln!(self.b, "state = {}u32; continue 'exec;", ts);
                return Ok(false);
            }
            0xa8 | 0xc9 | 0xa9 => {
                return Err("jsr/ret bytecode is not supported".to_string());
            }
            0xaa | 0xab => {
                self.gen_switch(insn)?;
                return Ok(false);
            }
            0xac..=0xb1 => {
                self.gen_return(op);
                return Ok(false);
            }
            0xb2..=0xb5 => self.gen_field(insn)?,
            0xb6..=0xb9 => self.gen_invoke(insn)?,
            0xba => self.gen_indy(insn)?,
            0xbb => self.gen_new(insn)?,
            0xbc => self.gen_newarray(insn)?,
            0xbd => self.gen_anewarray(insn)?,
            0xbe => {
                self.line("let _arr = vr(pop_v(&mut stack, &mut sp));");
                self.null_check("_arr");
                self.line("let _len = array_length(env, _arr);");
                self.line("push_v(&mut stack, &mut sp, V::I(_len));");
            }
            0xbf => {
                self.line("let _obj = vr(pop_v(&mut stack, &mut sp));");
                self.line("throw_athrow(env, _obj);");
                let pc = self.pc;
                self.exc_transition(pc);
                self.line("");
                return Ok(false);
            }
            0xc0 => {
                let idx = match insn.kind {
                    InsnKind::U16(i) => i,
                    _ => return Err("bad checkcast".to_string()),
                };
                let cls = self.class_name_of(idx)?;
                let lit = cstr_lit(&cls);
                self.line("let _o = vr(*top_v(&stack, sp));");
                let _ = writeln!(self.b, "let _ok = jni_checkcast(env, _o, {});", lit);
                self.check_exc();
                self.line("if !_ok { throw_cce(env); ");
                let pc = self.pc;
                self.exc_transition(pc);
                self.line(" }");
            }
            0xc1 => {
                let idx = match insn.kind {
                    InsnKind::U16(i) => i,
                    _ => return Err("bad instanceof".to_string()),
                };
                let cls = self.class_name_of(idx)?;
                let lit = cstr_lit(&cls);
                self.line("let _o = vr(pop_v(&mut stack, &mut sp));");
                let _ = writeln!(self.b, "let _r = jni_instanceof(env, _o, {});", lit);
                self.check_exc();
                self.line("push_v(&mut stack, &mut sp, V::I(if _r { 1 } else { 0 }));");
            }
            0xc2 | 0xc3 => {
                self.line("let _o = vr(pop_v(&mut stack, &mut sp));");
                self.null_check("_o");
                if op == 0xc2 {
                    self.line("jni_monitor_enter(env, _o);");
                } else {
                    self.line("jni_monitor_exit(env, _o);");
                }
                self.check_exc();
            }
            0xc5 => self.gen_multianewarray(insn)?,
            other => return Err(format!("unsupported opcode {:#x}", other)),
        }
        Ok(true)
    }

    fn gen_ldc(&mut self, insn: &Insn) -> Result<(), String> {
        let idx = match insn.kind {
            InsnKind::U8(i) => i as u16,
            InsnKind::U16(i) => i,
            _ => return Err("bad ldc operand".to_string()),
        };
        let entry = self
            .class
            .cp
            .get(idx as usize)
            .cloned()
            .ok_or_else(|| format!("bad constant pool index {}", idx))?;
        match entry {
            Cp::Integer(v) => {
                let _ = writeln!(self.b, "push_v(&mut stack, &mut sp, V::I({}));", v);
            }
            Cp::Float(bits) => {
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, V::F(f32::from_bits(0x{:08x}u32)));",
                    bits
                );
            }
            Cp::Long(v) => {
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, V::L(0x{:016x}u64 as i64));",
                    v as u64
                );
            }
            Cp::Double(bits) => {
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, V::D(f64::from_bits(0x{:016x}u64)));",
                    bits
                );
            }
            Cp::String(uidx) => {
                let bytes = self.class.cp_utf8(uidx)?.to_vec();
                let lit = cstr_lit(&bytes);
                let _ = writeln!(self.b, "let _s = intern_string(env, {});", lit);
                self.check_exc();
                self.line("push_v(&mut stack, &mut sp, V::R(_s));");
            }
            Cp::Class(_) => {
                let name = self.class_name_of(idx)?;
                let lit = cstr_lit(&name);
                let _ = writeln!(self.b, "let _c = find_class(env, {});", lit);
                self.check_exc();
                self.line("push_v(&mut stack, &mut sp, V::R(_c));");
            }
            Cp::MethodHandle(_, _)
            | Cp::MethodType(_)
            | Cp::Dynamic(_, _)
            | Cp::InvokeDynamic(_, _) => {
                return Err("ldc of method handle/type/dynamic is not supported".to_string());
            }
            _ => return Err(format!("invalid ldc constant at #{}", idx)),
        }
        Ok(())
    }

    fn gen_array_load(&mut self, op: u8) -> Result<(), String> {
        let kind = match op {
            0x2e => Kind::Int,
            0x2f => Kind::Long,
            0x30 => Kind::Float,
            0x31 => Kind::Double,
            0x32 => Kind::Ref,
            0x33 => Kind::Byte,
            0x34 => Kind::Char,
            0x35 => Kind::Short,
            _ => return Err("bad array load".to_string()),
        };
        self.line("let _idx = vi(pop_v(&mut stack, &mut sp));");
        self.line("let _arr = vr(pop_v(&mut stack, &mut sp));");
        self.null_check("_arr");
        let _ = writeln!(
            self.b,
            "let _r = jni_array_load(env, _arr, _idx, Kind::{:?});",
            kind
        );
        self.check_exc();
        self.line("push_v(&mut stack, &mut sp, _r);");
        Ok(())
    }

    fn gen_array_store(&mut self, op: u8) -> Result<(), String> {
        let kind = match op {
            0x4f => Kind::Int,
            0x50 => Kind::Long,
            0x51 => Kind::Float,
            0x52 => Kind::Double,
            0x53 => Kind::Ref,
            0x54 => Kind::Byte,
            0x55 => Kind::Char,
            0x56 => Kind::Short,
            _ => return Err("bad array store".to_string()),
        };
        self.line("let _val = pop_v(&mut stack, &mut sp);");
        self.line("let _idx = vi(pop_v(&mut stack, &mut sp));");
        self.line("let _arr = vr(pop_v(&mut stack, &mut sp));");
        self.null_check("_arr");
        let _ = writeln!(
            self.b,
            "jni_array_store(env, _arr, _idx, Kind::{:?}, _val);",
            kind
        );
        self.check_exc();
        Ok(())
    }

    fn gen_arith(&mut self, op: u8) -> Result<(), String> {
        match op {
            0x60 | 0x64 | 0x68 | 0x6c | 0x70 | 0x7e | 0x80 | 0x82 => {
                let expr = match op {
                    0x60 => "_a.wrapping_add(_b)",
                    0x64 => "_a.wrapping_sub(_b)",
                    0x68 => "_a.wrapping_mul(_b)",
                    0x6c => "_a.wrapping_div(_b)",
                    0x70 => "_a.wrapping_rem(_b)",
                    0x7e => "_a & _b",
                    0x80 => "_a | _b",
                    _ => "_a ^ _b",
                };
                self.line("let _b = vi(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vi(pop_v(&mut stack, &mut sp));");
                if op == 0x6c || op == 0x70 {
                    self.line("if _b == 0 { throw_div_zero(env); ");
                    let pc = self.pc;
                    self.exc_transition(pc);
                    self.line(" }");
                }
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, V::I({}));",
                    expr
                );
            }
            0x61 | 0x65 | 0x69 | 0x6d | 0x71 | 0x7f | 0x81 | 0x83 => {
                let expr = match op {
                    0x61 => "_a.wrapping_add(_b)",
                    0x65 => "_a.wrapping_sub(_b)",
                    0x69 => "_a.wrapping_mul(_b)",
                    0x6d => "_a.wrapping_div(_b)",
                    0x71 => "_a.wrapping_rem(_b)",
                    0x7f => "_a & _b",
                    0x81 => "_a | _b",
                    _ => "_a ^ _b",
                };
                self.line("let _b = vl(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vl(pop_v(&mut stack, &mut sp));");
                if op == 0x6d || op == 0x71 {
                    self.line("if _b == 0i64 { throw_div_zero(env); ");
                    let pc = self.pc;
                    self.exc_transition(pc);
                    self.line(" }");
                }
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, V::L({}));",
                    expr
                );
            }
            0x62 | 0x66 | 0x6a | 0x6e | 0x72 => {
                let expr = match op {
                    0x62 => "_a + _b",
                    0x66 => "_a - _b",
                    0x6a => "_a * _b",
                    0x6e => "_a / _b",
                    _ => "_a % _b",
                };
                self.line("let _b = vf(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vf(pop_v(&mut stack, &mut sp));");
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, V::F({}));",
                    expr
                );
            }
            0x63 | 0x67 | 0x6b | 0x6f | 0x73 => {
                let expr = match op {
                    0x63 => "_a + _b",
                    0x67 => "_a - _b",
                    0x6b => "_a * _b",
                    0x6f => "_a / _b",
                    _ => "_a % _b",
                };
                self.line("let _b = vd(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vd(pop_v(&mut stack, &mut sp));");
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, V::D({}));",
                    expr
                );
            }
            0x74 => {
                self.line("let _a = vi(pop_v(&mut stack, &mut sp));");
                self.line("push_v(&mut stack, &mut sp, V::I(_a.wrapping_neg()));");
            }
            0x75 => {
                self.line("let _a = vl(pop_v(&mut stack, &mut sp));");
                self.line("push_v(&mut stack, &mut sp, V::L(_a.wrapping_neg()));");
            }
            0x76 => {
                self.line("let _a = vf(pop_v(&mut stack, &mut sp));");
                self.line("push_v(&mut stack, &mut sp, V::F(-_a));");
            }
            0x77 => {
                self.line("let _a = vd(pop_v(&mut stack, &mut sp));");
                self.line("push_v(&mut stack, &mut sp, V::D(-_a));");
            }
            0x78 | 0x7a | 0x7c => {
                let expr = match op {
                    0x78 => "_a.wrapping_shl(_b as u32)",
                    0x7a => "_a.wrapping_shr(_b as u32)",
                    _ => "((_a as u32).wrapping_shr(_b as u32)) as i32",
                };
                self.line("let _b = vi(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vi(pop_v(&mut stack, &mut sp));");
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, V::I({}));",
                    expr
                );
            }
            0x79 | 0x7b | 0x7d => {
                let expr = match op {
                    0x79 => "_a.wrapping_shl(_b as u32)",
                    0x7b => "_a.wrapping_shr(_b as u32)",
                    _ => "((_a as u64).wrapping_shr(_b as u32)) as i64",
                };
                self.line("let _b = vi(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vl(pop_v(&mut stack, &mut sp));");
                let _ = writeln!(
                    self.b,
                    "push_v(&mut stack, &mut sp, V::L({}));",
                    expr
                );
            }
            _ => return Err(format!("bad arithmetic opcode {:#x}", op)),
        }
        Ok(())
    }

    fn gen_convert(&mut self, op: u8) {
        self.line("let _v = pop_v(&mut stack, &mut sp);");
        let expr = match op {
            0x85 => "V::L(vi(_v) as i64)",
            0x86 => "V::F(vi(_v) as f32)",
            0x87 => "V::D(vi(_v) as f64)",
            0x88 => "V::I(vl(_v) as i32)",
            0x89 => "V::F(vl(_v) as f32)",
            0x8a => "V::D(vl(_v) as f64)",
            0x8b => "V::I(vf(_v) as i32)",
            0x8c => "V::L(vf(_v) as i64)",
            0x8d => "V::D(vf(_v) as f64)",
            0x8e => "V::I(vd(_v) as i32)",
            0x8f => "V::L(vd(_v) as i64)",
            0x90 => "V::F(vd(_v) as f32)",
            0x91 => "V::I((vi(_v) as i8) as i32)",
            0x92 => "V::I((vi(_v) as u16) as i32)",
            0x93 => "V::I((vi(_v) as i16) as i32)",
            _ => "V::I(0)",
        };
        let _ = writeln!(self.b, "push_v(&mut stack, &mut sp, {});", expr);
    }

    fn gen_compare(&mut self, op: u8) {
        match op {
            0x94 => {
                self.line("let _b = vl(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vl(pop_v(&mut stack, &mut sp));");
                self.line("push_v(&mut stack, &mut sp, V::I(if _a > _b { 1 } else if _a < _b { -1 } else { 0 }));");
            }
            0x95 | 0x96 => {
                let nan = if op == 0x95 { "-1" } else { "1" };
                self.line("let _b = vf(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vf(pop_v(&mut stack, &mut sp));");
                let _ = writeln!(
                    self.b,
                    "let _r = if _a.is_nan() || _b.is_nan() {{ {} }} else if _a < _b {{ -1 }} else if _a > _b {{ 1 }} else {{ 0 }};",
                    nan
                );
                self.line("push_v(&mut stack, &mut sp, V::I(_r));");
            }
            _ => {
                let nan = if op == 0x97 { "-1" } else { "1" };
                self.line("let _b = vd(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vd(pop_v(&mut stack, &mut sp));");
                let _ = writeln!(
                    self.b,
                    "let _r = if _a.is_nan() || _b.is_nan() {{ {} }} else if _a < _b {{ -1 }} else if _a > _b {{ 1 }} else {{ 0 }};",
                    nan
                );
                self.line("push_v(&mut stack, &mut sp, V::I(_r));");
            }
        }
    }

    fn gen_if(&mut self, insn: &Insn) -> Result<(), String> {
        let target = match insn.kind {
            InsnKind::Branch { target } => target,
            _ => return Err("bad branch instruction".to_string()),
        };
        let ts = self.target_state(target)?;
        let next = self.next;
        let op = insn.op;
        match op {
            0x99..=0x9e => {
                let cond = match op {
                    0x99 => "_v == 0",
                    0x9a => "_v != 0",
                    0x9b => "_v < 0",
                    0x9c => "_v >= 0",
                    0x9d => "_v > 0",
                    _ => "_v <= 0",
                };
                self.line("let _v = vi(pop_v(&mut stack, &mut sp));");
                let _ = writeln!(
                    self.b,
                    "if {} {{ state = {}u32; }} else {{ state = {}u32; }} continue 'exec;",
                    cond, ts, next
                );
            }
            0x9f..=0xa4 => {
                let cond = match op {
                    0x9f => "_a == _b",
                    0xa0 => "_a != _b",
                    0xa1 => "_a < _b",
                    0xa2 => "_a >= _b",
                    0xa3 => "_a > _b",
                    _ => "_a <= _b",
                };
                self.line("let _b = vi(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vi(pop_v(&mut stack, &mut sp));");
                let _ = writeln!(
                    self.b,
                    "if {} {{ state = {}u32; }} else {{ state = {}u32; }} continue 'exec;",
                    cond, ts, next
                );
            }
            0xa5 | 0xa6 => {
                self.line("let _b = vr(pop_v(&mut stack, &mut sp));");
                self.line("let _a = vr(pop_v(&mut stack, &mut sp));");
                let cond = if op == 0xa5 {
                    "is_same_object(env, _a, _b)"
                } else {
                    "!is_same_object(env, _a, _b)"
                };
                let _ = writeln!(
                    self.b,
                    "if {} {{ state = {}u32; }} else {{ state = {}u32; }} continue 'exec;",
                    cond, ts, next
                );
            }
            0xc6 | 0xc7 => {
                self.line("let _a = vr(pop_v(&mut stack, &mut sp));");
                let cond = if op == 0xc6 {
                    "_a.is_null()"
                } else {
                    "!_a.is_null()"
                };
                let _ = writeln!(
                    self.b,
                    "if {} {{ state = {}u32; }} else {{ state = {}u32; }} continue 'exec;",
                    cond, ts, next
                );
            }
            _ => return Err("bad conditional branch".to_string()),
        }
        Ok(())
    }

    fn gen_switch(&mut self, insn: &Insn) -> Result<(), String> {
        self.line("let _k = vi(pop_v(&mut stack, &mut sp));");
        self.line("state = match _k {");
        match &insn.kind {
            InsnKind::TableSwitch {
                default,
                low,
                high,
                targets,
            } => {
                let ds = self.target_state(*default)?;
                for (i, t) in targets.iter().enumerate() {
                    let ts = self.target_state(*t)?;
                    let key = *low as i64 + i as i64;
                    let _ = writeln!(self.b, "    {} => {}u32,", key, ts);
                }
                let _ = writeln!(self.b, "    _ => {}u32,", ds);
                let _ = high;
            }
            InsnKind::LookupSwitch { default, pairs } => {
                let ds = self.target_state(*default)?;
                for (k, t) in pairs {
                    let ts = self.target_state(*t)?;
                    let _ = writeln!(self.b, "    {} => {}u32,", k, ts);
                }
                let _ = writeln!(self.b, "    _ => {}u32,", ds);
            }
            _ => return Err("bad switch".to_string()),
        }
        self.line("};");
        self.line("continue 'exec;");
        Ok(())
    }

    fn gen_return(&mut self, op: u8) {
        if op == 0xb1 {
            self.line("return;");
            return;
        }
        self.line("let _v = pop_v(&mut stack, &mut sp);");
        match op {
            0xac => match self.md.ret.kind {
                Kind::Boolean => self.line("return (vi(_v) as u8);"),
                Kind::Byte => self.line("return (vi(_v) as i8);"),
                Kind::Char => self.line("return (vi(_v) as u16);"),
                Kind::Short => self.line("return (vi(_v) as i16);"),
                _ => self.line("return vi(_v);"),
            },
            0xad => self.line("return vl(_v);"),
            0xae => self.line("return vf(_v);"),
            0xaf => self.line("return vd(_v);"),
            0xb0 => self.line("return vr(_v);"),
            _ => self.line("return;"),
        }
    }

    fn gen_field(&mut self, insn: &Insn) -> Result<(), String> {
        let idx = match insn.kind {
            InsnKind::U16(i) => i,
            _ => return Err("bad field operand".to_string()),
        };
        let (owner, name, desc) = self.member_of(idx)?;
        let kind = parse_field_descriptor(&desc)?.kind;
        let ol = cstr_lit(&owner);
        let nl = cstr_lit(&name);
        let dl = cstr_lit(&desc);
        match insn.op {
            0xb2 => {
                let _ = writeln!(
                    self.b,
                    "let _r = jni_get_static(env, {}, {}, {}, Kind::{:?});",
                    ol, nl, dl, kind
                );
                self.check_exc();
                self.line("push_v(&mut stack, &mut sp, _r);");
            }
            0xb3 => {
                self.line("let _val = pop_v(&mut stack, &mut sp);");
                let _ = writeln!(
                    self.b,
                    "jni_put_static(env, {}, {}, {}, Kind::{:?}, _val);",
                    ol, nl, dl, kind
                );
                self.check_exc();
            }
            0xb4 => {
                self.line("let _obj = vr(pop_v(&mut stack, &mut sp));");
                self.null_check("_obj");
                let _ = writeln!(
                    self.b,
                    "let _r = jni_get_field(env, _obj, {}, {}, {}, Kind::{:?});",
                    ol, nl, dl, kind
                );
                self.check_exc();
                self.line("push_v(&mut stack, &mut sp, _r);");
            }
            0xb5 => {
                self.line("let _val = pop_v(&mut stack, &mut sp);");
                self.line("let _obj = vr(pop_v(&mut stack, &mut sp));");
                self.null_check("_obj");
                let _ = writeln!(
                    self.b,
                    "jni_put_field(env, _obj, {}, {}, {}, Kind::{:?}, _val);",
                    ol, nl, dl, kind
                );
                self.check_exc();
            }
            _ => return Err("bad field opcode".to_string()),
        }
        Ok(())
    }

    fn gen_invoke(&mut self, insn: &Insn) -> Result<(), String> {
        if let InsnKind::InvokeDynamic { .. } = insn.kind {
            return self.gen_indy(insn);
        }
        let idx = match insn.kind {
            InsnKind::U16(i) => i,
            InsnKind::InvokeInterface { index } => index,
            _ => return Err("bad invoke operand".to_string()),
        };
        let (owner, name, desc) = self.member_of(idx)?;
        let md = parse_method_descriptor(&desc)?;
        let is_static = insn.op == 0xb8;
        let n = md.params.len();
        for k in (0..n).rev() {
            let _ = writeln!(self.b, "let _a{} = pop_v(&mut stack, &mut sp);", k);
        }
        if !is_static {
            self.line("let _obj = vr(pop_v(&mut stack, &mut sp));");
        }
        let arg_exprs: Vec<String> = md
            .params
            .iter()
            .enumerate()
            .map(|(k, ty)| jv_ctor(ty.kind, &v_extract(ty.kind, &format!("_a{}", k))))
            .collect();
        let _ = writeln!(
            self.b,
            "let _args: [JValue; {}] = [{}];",
            n,
            arg_exprs.join(", ")
        );
        let ol = cstr_lit(&owner);
        let nl = cstr_lit(&name);
        let dl = cstr_lit(&desc);
        let ret = md.ret.kind;
        let call = match insn.op {
            0xb6 | 0xb9 => format!(
                "jni_invoke_virtual(env, _obj, {}, {}, {}, Kind::{:?}, &_args)",
                ol, nl, dl, ret
            ),
            0xb7 => format!(
                "jni_invoke_special(env, _obj, {}, {}, {}, Kind::{:?}, &_args)",
                ol, nl, dl, ret
            ),
            _ => format!(
                "jni_invoke_static(env, {}, {}, {}, Kind::{:?}, &_args)",
                ol, nl, dl, ret
            ),
        };
        if ret == Kind::Void {
            let _ = writeln!(self.b, "{};", call);
            self.check_exc();
        } else {
            let _ = writeln!(self.b, "let _r = {};", call);
            self.check_exc();
            self.line("push_v(&mut stack, &mut sp, _r);");
        }
        Ok(())
    }

    fn gen_indy(&mut self, insn: &Insn) -> Result<(), String> {
        let idx = match insn.kind {
            InsnKind::InvokeDynamic { index } => index,
            _ => return Err("bad invokedynamic operand".to_string()),
        };
        let (bs_idx, nat_idx) = match self.class.cp.get(idx as usize) {
            Some(Cp::InvokeDynamic(b, n)) => (*b, *n),
            _ => return Err("bad invokedynamic constant".to_string()),
        };
        let (name, desc) = self.class.cp_name_and_type(nat_idx)?;
        if name != b"makeConcatWithConstants" && name != b"makeConcat" {
            return Err("invokedynamic is not supported".to_string());
        }
        let (mh_idx, bs_args) = self.class.bootstrap_method(bs_idx)?;
        let (owner, _, _) = self.class.resolve_method_handle(mh_idx)?;
        if owner != b"java/lang/invoke/StringConcatFactory" {
            return Err("invokedynamic is not supported".to_string());
        }
        let md = parse_method_descriptor(&desc)?;
        let recipe: Vec<u8> = if name == b"makeConcat" {
            vec![1u8; md.params.len()]
        } else {
            let first = *bs_args.first().ok_or_else(|| "missing concat recipe".to_string())?;
            match self.class.cp.get(first as usize) {
                Some(Cp::String(u)) => self.class.cp_utf8(*u)?.to_vec(),
                _ => return Err("bad concat recipe".to_string()),
            }
        };
        let mut static_consts: Vec<Vec<u8>> = Vec::new();
        for &a in bs_args.iter().skip(1) {
            let bytes = match self.class.cp.get(a as usize) {
                Some(Cp::String(u)) => self.class.cp_utf8(*u)?.to_vec(),
                Some(Cp::Integer(v)) => v.to_string().into_bytes(),
                Some(Cp::Long(v)) => v.to_string().into_bytes(),
                Some(Cp::Float(bits)) => f32::from_bits(*bits).to_string().into_bytes(),
                Some(Cp::Double(bits)) => f64::from_bits(*bits).to_string().into_bytes(),
                _ => return Err("unsupported concat constant".to_string()),
            };
            static_consts.push(bytes);
        }
        let mut segs: Vec<String> = Vec::new();
        let mut literal: Vec<u8> = Vec::new();
        let mut arg_idx = 0usize;
        let mut const_idx = 0usize;
        for &b in &recipe {
            match b {
                1 => {
                    if !literal.is_empty() {
                        segs.push(format!("ConcatSeg::Lit({})", byte_lit(&literal)));
                        literal.clear();
                    }
                    let kind = md
                        .params
                        .get(arg_idx)
                        .map(|t| t.kind)
                        .ok_or_else(|| "bad concat recipe".to_string())?;
                    segs.push(format!("ConcatSeg::Arg({}, Kind::{:?})", arg_idx, kind));
                    arg_idx += 1;
                }
                2 => {
                    let bytes = static_consts
                        .get(const_idx)
                        .ok_or_else(|| "bad concat constant placeholder".to_string())?;
                    literal.extend_from_slice(bytes);
                    const_idx += 1;
                }
                _ => literal.push(b),
            }
        }
        if !literal.is_empty() {
            segs.push(format!("ConcatSeg::Lit({})", byte_lit(&literal)));
        }
        let n = md.params.len();
        for k in (0..n).rev() {
            let _ = writeln!(self.b, "let _a{} = pop_v(&mut stack, &mut sp);", k);
        }
        let arg_exprs: Vec<String> = md
            .params
            .iter()
            .enumerate()
            .map(|(k, ty)| jv_ctor(ty.kind, &v_extract(ty.kind, &format!("_a{}", k))))
            .collect();
        let _ = writeln!(self.b, "let _segs: &[ConcatSeg] = &[{}];", segs.join(", "));
        let _ = writeln!(self.b, "let _args: [JValue; {}] = [{}];", n, arg_exprs.join(", "));
        self.line("let _r = j2n_concat(env, _segs, &_args);");
        self.check_exc();
        self.line("push_v(&mut stack, &mut sp, V::R(_r));");
        Ok(())
    }

    fn gen_new(&mut self, insn: &Insn) -> Result<(), String> {
        let idx = match insn.kind {
            InsnKind::U16(i) => i,
            _ => return Err("bad new operand".to_string()),
        };
        let name = self.class_name_of(idx)?;
        let lit = cstr_lit(&name);
        let _ = writeln!(self.b, "let _cls = find_class(env, {});", lit);
        self.check_exc();
        self.line("if _cls.is_null() { ");
        let pc = self.pc;
        self.exc_transition(pc);
        self.line(" }");
        self.line("let _o = alloc_object(env, _cls);");
        self.check_exc();
        self.line("push_v(&mut stack, &mut sp, V::R(_o));");
        Ok(())
    }

    fn gen_newarray(&mut self, insn: &Insn) -> Result<(), String> {
        let atype = match insn.kind {
            InsnKind::U8(a) => a,
            _ => return Err("bad newarray operand".to_string()),
        };
        self.line("let _c = vi(pop_v(&mut stack, &mut sp));");
        let _ = writeln!(
            self.b,
            "let _o = jni_new_primitive_array(env, {}, _c);",
            atype
        );
        self.check_exc();
        self.line("push_v(&mut stack, &mut sp, V::R(_o));");
        Ok(())
    }

    fn gen_anewarray(&mut self, insn: &Insn) -> Result<(), String> {
        let idx = match insn.kind {
            InsnKind::U16(i) => i,
            _ => return Err("bad anewarray operand".to_string()),
        };
        let name = self.class_name_of(idx)?;
        let lit = cstr_lit(&name);
        self.line("let _c = vi(pop_v(&mut stack, &mut sp));");
        let _ = writeln!(self.b, "let _o = jni_anewarray(env, {}, _c);", lit);
        self.check_exc();
        self.line("push_v(&mut stack, &mut sp, V::R(_o));");
        Ok(())
    }

    fn gen_multianewarray(&mut self, insn: &Insn) -> Result<(), String> {
        let (idx, dims) = match insn.kind {
            InsnKind::MultiANewArray { index, dims } => (index, dims as usize),
            _ => return Err("bad multianewarray operand".to_string()),
        };
        let name = self.class_name_of(idx)?;
        let lit = cstr_lit(&name);
        let _ = writeln!(self.b, "let mut _dims: [i32; {}] = [0; {}];", dims, dims);
        for i in (0..dims).rev() {
            let _ = writeln!(
                self.b,
                "_dims[{}] = vi(pop_v(&mut stack, &mut sp));",
                i
            );
        }
        let _ = writeln!(self.b, "let _o = jni_multi_array(env, {}, &_dims);", lit);
        self.check_exc();
        self.line("push_v(&mut stack, &mut sp, V::R(_o));");
        Ok(())
    }
}
