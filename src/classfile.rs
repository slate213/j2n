pub const ACC_INTERFACE: u16 = 0x0200;
pub const ACC_PRIVATE: u16 = 0x0002;
pub const ACC_STATIC: u16 = 0x0008;
pub const ACC_NATIVE: u16 = 0x0100;
pub const ACC_ABSTRACT: u16 = 0x0400;
pub const ACC_SYNTHETIC: u16 = 0x1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cp {
    Unused,
    Utf8(Vec<u8>),
    Integer(i32),
    Float(u32),
    Long(i64),
    Double(u64),
    Class(u16),
    String(u16),
    Fieldref(u16, u16),
    Methodref(u16, u16),
    InterfaceMethodref(u16, u16),
    NameAndType(u16, u16),
    MethodHandle(u8, u16),
    MethodType(u16),
    Dynamic(u16, u16),
    InvokeDynamic(u16, u16),
    Module(u16),
    Package(u16),
}

#[derive(Clone, Debug)]
pub struct Attribute {
    pub name_index: u16,
    pub info: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Member {
    pub access_flags: u16,
    pub name_index: u16,
    pub descriptor_index: u16,
    pub attributes: Vec<Attribute>,
}

#[derive(Clone, Debug)]
pub struct ExceptionEntry {
    pub start_pc: u16,
    pub end_pc: u16,
    pub handler_pc: u16,
    pub catch_type: u16,
}

#[derive(Clone, Debug)]
pub struct CodeInfo {
    pub max_stack: u16,
    pub max_locals: u16,
    pub code: Vec<u8>,
    pub exceptions: Vec<ExceptionEntry>,
}

impl CodeInfo {
    pub fn parse(info: &[u8]) -> Result<CodeInfo, String> {
        let mut r = Reader::new(info);
        let max_stack = r.u2()?;
        let max_locals = r.u2()?;
        let code_len = r.u4()? as usize;
        let code = r.bytes(code_len)?.to_vec();
        let exc_len = r.u2()? as usize;
        let mut exceptions = Vec::with_capacity(exc_len);
        for _ in 0..exc_len {
            exceptions.push(ExceptionEntry {
                start_pc: r.u2()?,
                end_pc: r.u2()?,
                handler_pc: r.u2()?,
                catch_type: r.u2()?,
            });
        }
        Ok(CodeInfo {
            max_stack,
            max_locals,
            code,
            exceptions,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + self.code.len() + self.exceptions.len() * 8);
        out.extend_from_slice(&self.max_stack.to_be_bytes());
        out.extend_from_slice(&self.max_locals.to_be_bytes());
        out.extend_from_slice(&(self.code.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.code);
        out.extend_from_slice(&(self.exceptions.len() as u16).to_be_bytes());
        for e in &self.exceptions {
            out.extend_from_slice(&e.start_pc.to_be_bytes());
            out.extend_from_slice(&e.end_pc.to_be_bytes());
            out.extend_from_slice(&e.handler_pc.to_be_bytes());
            out.extend_from_slice(&e.catch_type.to_be_bytes());
        }
        out.extend_from_slice(&0u16.to_be_bytes());
        out
    }
}

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    fn need(&self, n: usize) -> Result<(), String> {
        if self.pos + n > self.data.len() {
            Err(format!(
                "unexpected end of class file at offset {} (need {} bytes)",
                self.pos, n
            ))
        } else {
            Ok(())
        }
    }

    pub fn u1(&mut self) -> Result<u8, String> {
        self.need(1)?;
        let v = self.data[self.pos];
        self.pos += 1;
        Ok(v)
    }

    pub fn u2(&mut self) -> Result<u16, String> {
        self.need(2)?;
        let v = u16::from_be_bytes([self.data[self.pos], self.data[self.pos + 1]]);
        self.pos += 2;
        Ok(v)
    }

    pub fn u4(&mut self) -> Result<u32, String> {
        self.need(4)?;
        let v = u32::from_be_bytes([
            self.data[self.pos],
            self.data[self.pos + 1],
            self.data[self.pos + 2],
            self.data[self.pos + 3],
        ]);
        self.pos += 4;
        Ok(v)
    }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        self.need(n)?;
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }
}

#[derive(Clone, Debug)]
pub struct ClassFile {
    pub minor_version: u16,
    pub major_version: u16,
    pub cp: Vec<Cp>,
    pub access_flags: u16,
    pub this_class: u16,
    pub super_class: u16,
    pub interfaces: Vec<u16>,
    pub fields: Vec<Member>,
    pub methods: Vec<Member>,
    pub attributes: Vec<Attribute>,
}

fn parse_attributes(r: &mut Reader) -> Result<Vec<Attribute>, String> {
    let count = r.u2()? as usize;
    let mut attrs = Vec::with_capacity(count);
    for _ in 0..count {
        let name_index = r.u2()?;
        let len = r.u4()? as usize;
        let info = r.bytes(len)?.to_vec();
        attrs.push(Attribute { name_index, info });
    }
    Ok(attrs)
}

fn write_attributes(out: &mut Vec<u8>, attrs: &[Attribute]) {
    out.extend_from_slice(&(attrs.len() as u16).to_be_bytes());
    for a in attrs {
        out.extend_from_slice(&a.name_index.to_be_bytes());
        out.extend_from_slice(&(a.info.len() as u32).to_be_bytes());
        out.extend_from_slice(&a.info);
    }
}

fn parse_members(r: &mut Reader) -> Result<Vec<Member>, String> {
    let count = r.u2()? as usize;
    let mut members = Vec::with_capacity(count);
    for _ in 0..count {
        let access_flags = r.u2()?;
        let name_index = r.u2()?;
        let descriptor_index = r.u2()?;
        let attributes = parse_attributes(r)?;
        members.push(Member {
            access_flags,
            name_index,
            descriptor_index,
            attributes,
        });
    }
    Ok(members)
}

fn write_members(out: &mut Vec<u8>, members: &[Member]) {
    out.extend_from_slice(&(members.len() as u16).to_be_bytes());
    for m in members {
        out.extend_from_slice(&m.access_flags.to_be_bytes());
        out.extend_from_slice(&m.name_index.to_be_bytes());
        out.extend_from_slice(&m.descriptor_index.to_be_bytes());
        write_attributes(out, &m.attributes);
    }
}

impl ClassFile {
    pub fn parse(data: &[u8]) -> Result<ClassFile, String> {
        let mut r = Reader::new(data);
        let magic = r.u4()?;
        if magic != 0xCAFEBABE {
            return Err(format!("bad class file magic {:#x}", magic));
        }
        let minor_version = r.u2()?;
        let major_version = r.u2()?;
        if major_version < 45 || major_version > 200 {
            return Err(format!("unsupported class file major version {}", major_version));
        }
        let cp_count = r.u2()? as usize;
        let mut cp = vec![Cp::Unused];
        while cp.len() < cp_count {
            let tag = r.u1()?;
            let entry = match tag {
                1 => {
                    let len = r.u2()? as usize;
                    Cp::Utf8(r.bytes(len)?.to_vec())
                }
                3 => Cp::Integer(r.u4()? as i32),
                4 => Cp::Float(r.u4()?),
                5 => {
                    let hi = r.u4()? as u64;
                    let lo = r.u4()? as u64;
                    Cp::Long(((hi << 32) | lo) as i64)
                }
                6 => {
                    let hi = r.u4()? as u64;
                    let lo = r.u4()? as u64;
                    Cp::Double((hi << 32) | lo)
                }
                7 => Cp::Class(r.u2()?),
                8 => Cp::String(r.u2()?),
                9 => Cp::Fieldref(r.u2()?, r.u2()?),
                10 => Cp::Methodref(r.u2()?, r.u2()?),
                11 => Cp::InterfaceMethodref(r.u2()?, r.u2()?),
                12 => Cp::NameAndType(r.u2()?, r.u2()?),
                15 => Cp::MethodHandle(r.u1()?, r.u2()?),
                16 => Cp::MethodType(r.u2()?),
                17 => Cp::Dynamic(r.u2()?, r.u2()?),
                18 => Cp::InvokeDynamic(r.u2()?, r.u2()?),
                19 => Cp::Module(r.u2()?),
                20 => Cp::Package(r.u2()?),
                other => return Err(format!("unknown constant pool tag {}", other)),
            };
            let wide = matches!(entry, Cp::Long(_) | Cp::Double(_));
            cp.push(entry);
            if wide {
                cp.push(Cp::Unused);
            }
        }
        if cp.len() != cp_count {
            return Err("constant pool overflow".to_string());
        }
        let access_flags = r.u2()?;
        let this_class = r.u2()?;
        let super_class = r.u2()?;
        let iface_count = r.u2()? as usize;
        let mut interfaces = Vec::with_capacity(iface_count);
        for _ in 0..iface_count {
            interfaces.push(r.u2()?);
        }
        let fields = parse_members(&mut r)?;
        let methods = parse_members(&mut r)?;
        let attributes = parse_attributes(&mut r)?;
        if r.remaining() != 0 {
            return Err(format!(
                "{} trailing bytes after class file",
                r.remaining()
            ));
        }
        Ok(ClassFile {
            minor_version,
            major_version,
            cp,
            access_flags,
            this_class,
            super_class,
            interfaces,
            fields,
            methods,
            attributes,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1024);
        out.extend_from_slice(&0xCAFEBABEu32.to_be_bytes());
        out.extend_from_slice(&self.minor_version.to_be_bytes());
        out.extend_from_slice(&self.major_version.to_be_bytes());
        out.extend_from_slice(&(self.cp.len() as u16).to_be_bytes());
        for entry in self.cp.iter().skip(1) {
            match entry {
                Cp::Unused => {}
                Cp::Utf8(v) => {
                    out.push(1);
                    out.extend_from_slice(&(v.len() as u16).to_be_bytes());
                    out.extend_from_slice(v);
                }
                Cp::Integer(v) => {
                    out.push(3);
                    out.extend_from_slice(&(*v as u32).to_be_bytes());
                }
                Cp::Float(v) => {
                    out.push(4);
                    out.extend_from_slice(&v.to_be_bytes());
                }
                Cp::Long(v) => {
                    out.push(5);
                    out.extend_from_slice(&v.to_be_bytes());
                }
                Cp::Double(v) => {
                    out.push(6);
                    out.extend_from_slice(&v.to_be_bytes());
                }
                Cp::Class(v) => {
                    out.push(7);
                    out.extend_from_slice(&v.to_be_bytes());
                }
                Cp::String(v) => {
                    out.push(8);
                    out.extend_from_slice(&v.to_be_bytes());
                }
                Cp::Fieldref(a, b) => {
                    out.push(9);
                    out.extend_from_slice(&a.to_be_bytes());
                    out.extend_from_slice(&b.to_be_bytes());
                }
                Cp::Methodref(a, b) => {
                    out.push(10);
                    out.extend_from_slice(&a.to_be_bytes());
                    out.extend_from_slice(&b.to_be_bytes());
                }
                Cp::InterfaceMethodref(a, b) => {
                    out.push(11);
                    out.extend_from_slice(&a.to_be_bytes());
                    out.extend_from_slice(&b.to_be_bytes());
                }
                Cp::NameAndType(a, b) => {
                    out.push(12);
                    out.extend_from_slice(&a.to_be_bytes());
                    out.extend_from_slice(&b.to_be_bytes());
                }
                Cp::MethodHandle(kind, idx) => {
                    out.push(15);
                    out.push(*kind);
                    out.extend_from_slice(&idx.to_be_bytes());
                }
                Cp::MethodType(v) => {
                    out.push(16);
                    out.extend_from_slice(&v.to_be_bytes());
                }
                Cp::Dynamic(a, b) => {
                    out.push(17);
                    out.extend_from_slice(&a.to_be_bytes());
                    out.extend_from_slice(&b.to_be_bytes());
                }
                Cp::InvokeDynamic(a, b) => {
                    out.push(18);
                    out.extend_from_slice(&a.to_be_bytes());
                    out.extend_from_slice(&b.to_be_bytes());
                }
                Cp::Module(v) => {
                    out.push(19);
                    out.extend_from_slice(&v.to_be_bytes());
                }
                Cp::Package(v) => {
                    out.push(20);
                    out.extend_from_slice(&v.to_be_bytes());
                }
            }
        }
        out.extend_from_slice(&self.access_flags.to_be_bytes());
        out.extend_from_slice(&self.this_class.to_be_bytes());
        out.extend_from_slice(&self.super_class.to_be_bytes());
        out.extend_from_slice(&(self.interfaces.len() as u16).to_be_bytes());
        for i in &self.interfaces {
            out.extend_from_slice(&i.to_be_bytes());
        }
        write_members(&mut out, &self.fields);
        write_members(&mut out, &self.methods);
        write_attributes(&mut out, &self.attributes);
        out
    }

    pub fn cp_utf8(&self, idx: u16) -> Result<&[u8], String> {
        match self.cp.get(idx as usize) {
            Some(Cp::Utf8(v)) => Ok(v.as_slice()),
            _ => Err(format!("constant #{} is not Utf8", idx)),
        }
    }

    pub fn cp_class_name(&self, idx: u16) -> Result<&[u8], String> {
        match self.cp.get(idx as usize) {
            Some(Cp::Class(nidx)) => self.cp_utf8(*nidx),
            _ => Err(format!("constant #{} is not Class", idx)),
        }
    }

    pub fn cp_name_and_type(&self, idx: u16) -> Result<(&[u8], &[u8]), String> {
        match self.cp.get(idx as usize) {
            Some(Cp::NameAndType(n, d)) => Ok((self.cp_utf8(*n)?, self.cp_utf8(*d)?)),
            _ => Err(format!("constant #{} is not NameAndType", idx)),
        }
    }

    pub fn record_components(&self) -> Result<Option<Vec<(Vec<u8>, Vec<u8>)>>, String> {
        let attr = match self
            .attributes
            .iter()
            .find(|a| self.attr_name(a).map_or(false, |n| n == b"Record"))
        {
            Some(a) => a,
            None => return Ok(None),
        };
        let mut r = Reader::new(&attr.info);
        let count = r.u2()? as usize;
        let mut comps = Vec::with_capacity(count);
        for _ in 0..count {
            let name_idx = r.u2()?;
            let desc_idx = r.u2()?;
            let attrs_count = r.u2()? as usize;
            for _ in 0..attrs_count {
                let _name = r.u2()?;
                let len = r.u4()? as usize;
                let _ = r.bytes(len)?;
            }
            comps.push((self.cp_utf8(name_idx)?.to_vec(), self.cp_utf8(desc_idx)?.to_vec()));
        }
        Ok(Some(comps))
    }

    pub fn resolve_method_handle(&self, idx: u16) -> Result<(&[u8], &[u8], &[u8]), String> {
        match self.cp.get(idx as usize) {
            Some(Cp::MethodHandle(_, ref_idx)) => self.resolve_member_ref(*ref_idx),
            _ => Err(format!("constant #{} is not a MethodHandle", idx)),
        }
    }

    pub fn bootstrap_method(&self, index: u16) -> Result<(u16, Vec<u16>), String> {
        let attr = self
            .attributes
            .iter()
            .find(|a| self.attr_name(a).map_or(false, |n| n == b"BootstrapMethods"))
            .ok_or_else(|| "missing BootstrapMethods attribute".to_string())?;
        let mut r = Reader::new(&attr.info);
        let count = r.u2()? as usize;
        if index as usize >= count {
            return Err(format!("bootstrap method index {} out of range", index));
        }
        for i in 0..count {
            let ref_idx = r.u2()?;
            let nargs = r.u2()? as usize;
            let mut args = Vec::with_capacity(nargs);
            for _ in 0..nargs {
                args.push(r.u2()?);
            }
            if i == index as usize {
                return Ok((ref_idx, args));
            }
        }
        Err(format!("bootstrap method index {} not found", index))
    }

    pub fn resolve_member_ref(&self, idx: u16) -> Result<(&[u8], &[u8], &[u8]), String> {
        let (class_idx, nat_idx) = match self.cp.get(idx as usize) {
            Some(Cp::Fieldref(c, n))
            | Some(Cp::Methodref(c, n))
            | Some(Cp::InterfaceMethodref(c, n)) => (*c, *n),
            _ => return Err(format!("constant #{} is not a member reference", idx)),
        };
        let class = self.cp_class_name(class_idx)?;
        let (name, desc) = self.cp_name_and_type(nat_idx)?;
        Ok((class, name, desc))
    }

    pub fn class_name(&self) -> Result<&[u8], String> {
        self.cp_class_name(self.this_class)
    }

    pub fn member_name(&self, member: &Member) -> Result<&[u8], String> {
        self.cp_utf8(member.name_index)
    }

    pub fn member_desc(&self, member: &Member) -> Result<&[u8], String> {
        self.cp_utf8(member.descriptor_index)
    }

    pub fn attr_name<'a>(&'a self, attr: &'a Attribute) -> Result<&'a [u8], String> {
        self.cp_utf8(attr.name_index)
    }

    pub fn find_code_attr<'a>(&'a self, member: &'a Member) -> Result<Option<&'a Attribute>, String> {
        for attr in &member.attributes {
            if self.attr_name(attr)? == b"Code" {
                return Ok(Some(attr));
            }
        }
        Ok(None)
    }

    fn find_utf8(&self, bytes: &[u8]) -> Option<u16> {
        for (i, e) in self.cp.iter().enumerate().skip(1) {
            if let Cp::Utf8(v) = e {
                if v.as_slice() == bytes {
                    return Some(i as u16);
                }
            }
        }
        None
    }

    pub fn add_utf8(&mut self, bytes: &[u8]) -> u16 {
        if let Some(i) = self.find_utf8(bytes) {
            return i;
        }
        self.cp.push(Cp::Utf8(bytes.to_vec()));
        (self.cp.len() - 1) as u16
    }

    pub fn add_class(&mut self, name: &[u8]) -> u16 {
        let nidx = self.add_utf8(name);
        for (i, e) in self.cp.iter().enumerate().skip(1) {
            if let Cp::Class(n) = e {
                if *n == nidx {
                    return i as u16;
                }
            }
        }
        self.cp.push(Cp::Class(nidx));
        (self.cp.len() - 1) as u16
    }

    pub fn add_name_and_type(&mut self, name: &[u8], desc: &[u8]) -> u16 {
        let nidx = self.add_utf8(name);
        let didx = self.add_utf8(desc);
        for (i, e) in self.cp.iter().enumerate().skip(1) {
            if let Cp::NameAndType(n, d) = e {
                if *n == nidx && *d == didx {
                    return i as u16;
                }
            }
        }
        self.cp.push(Cp::NameAndType(nidx, didx));
        (self.cp.len() - 1) as u16
    }

    pub fn add_methodref(&mut self, class: &[u8], name: &[u8], desc: &[u8]) -> u16 {
        let cidx = self.add_class(class);
        let nat = self.add_name_and_type(name, desc);
        for (i, e) in self.cp.iter().enumerate().skip(1) {
            if let Cp::Methodref(c, n) = e {
                if *c == cidx && *n == nat {
                    return i as u16;
                }
            }
        }
        self.cp.push(Cp::Methodref(cidx, nat));
        (self.cp.len() - 1) as u16
    }

    pub fn add_package(&mut self, name: &[u8]) -> u16 {
        let nidx = self.add_utf8(name);
        for (i, e) in self.cp.iter().enumerate().skip(1) {
            if let Cp::Package(n) = e {
                if *n == nidx {
                    return i as u16;
                }
            }
        }
        self.cp.push(Cp::Package(nidx));
        (self.cp.len() - 1) as u16
    }

    pub fn add_module_package(&mut self, package: &[u8]) -> Result<(), String> {
        let pkg_idx = self.add_package(package);
        let mp_name = match self
            .cp
            .iter()
            .enumerate()
            .skip(1)
            .find_map(|(i, e)| match e {
                Cp::Utf8(v) if v.as_slice() == b"ModulePackages" => Some(i as u16),
                _ => None,
            }) {
            Some(i) => i,
            None => return Ok(()),
        };
        for attr in &mut self.attributes {
            if attr.name_index == mp_name {
                let mut r = Reader::new(&attr.info);
                let count = r.u2()? as usize;
                let needed = 2 + count * 2;
                if attr.info.len() < needed {
                    return Err("truncated ModulePackages attribute".to_string());
                }
                let mut present = false;
                for i in 0..count {
                    let off = 2 + i * 2;
                    let v = u16::from_be_bytes([attr.info[off], attr.info[off + 1]]);
                    if v == pkg_idx {
                        present = true;
                        break;
                    }
                }
                if present {
                    return Ok(());
                }
                let new_count = (count + 1) as u16;
                attr.info[0..2].copy_from_slice(&new_count.to_be_bytes());
                attr.info.extend_from_slice(&pkg_idx.to_be_bytes());
                return Ok(());
            }
        }
        Ok(())
    }

    pub fn set_method_code(&mut self, method_idx: usize, code: Option<&CodeInfo>) -> Result<(), String> {
        let code_name_idx = self.add_utf8(b"Code");
        let method = self
            .methods
            .get_mut(method_idx)
            .ok_or_else(|| "method index out of range".to_string())?;
        method.attributes.retain(|a| a.name_index != code_name_idx);
        if let Some(code) = code {
            method.attributes.push(Attribute {
                name_index: code_name_idx,
                info: code.to_bytes(),
            });
        }
        Ok(())
    }
}

pub fn parse_code_attr(class: &ClassFile, member: &Member) -> Result<Option<CodeInfo>, String> {
    match class.find_code_attr(member)? {
        Some(attr) => Ok(Some(CodeInfo::parse(&attr.info)?)),
        None => Ok(None),
    }
}

fn skip_element_value(r: &mut Reader) -> Result<(), String> {
    let tag = r.u1()?;
    match tag {
        b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b's' | b'c' => {
            r.u2()?;
        }
        b'e' => {
            r.u2()?;
            r.u2()?;
        }
        b'@' => skip_annotation(r)?,
        b'[' => {
            let n = r.u2()?;
            for _ in 0..n {
                skip_element_value(r)?;
            }
        }
        other => return Err(format!("unknown annotation element tag {:?}", other as char)),
    }
    Ok(())
}

fn skip_annotation(r: &mut Reader) -> Result<(), String> {
    r.u2()?;
    let pairs = r.u2()?;
    for _ in 0..pairs {
        r.u2()?;
        skip_element_value(r)?;
    }
    Ok(())
}

pub fn annotation_attrs_class<'a>(class: &'a ClassFile, attrs: &'a [Attribute]) -> Vec<&'a str> {
    let mut out = Vec::new();
    for attr in attrs {
        let name = match class.cp_utf8(attr.name_index) {
            Ok(n) => n,
            Err(_) => continue,
        };
        if name != b"RuntimeVisibleAnnotations" && name != b"RuntimeInvisibleAnnotations" {
            continue;
        }
        let mut r = Reader::new(&attr.info);
        let count = match r.u2() {
            Ok(c) => c,
            Err(_) => continue,
        };
        for _ in 0..count {
            let type_index = match r.u2() {
                Ok(t) => t,
                Err(_) => break,
            };
            if let Ok(desc) = class.cp_utf8(type_index) {
                if let Ok(s) = std::str::from_utf8(desc) {
                    out.push(s);
                }
            }
            let pairs = match r.u2() {
                Ok(p) => p,
                Err(_) => break,
            };
            let mut ok = true;
            for _ in 0..pairs {
                if r.u2().is_err() || skip_element_value(&mut r).is_err() {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
        }
    }
    out
}

pub fn member_annotations<'a>(class: &'a ClassFile, member: &'a Member) -> Vec<&'a str> {
    annotation_attrs_class(class, &member.attributes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_class(cp: Vec<Cp>, attributes: Vec<Attribute>) -> ClassFile {
        ClassFile {
            minor_version: 0,
            major_version: 61,
            cp,
            access_flags: 0,
            this_class: 1,
            super_class: 2,
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            attributes,
        }
    }

    #[test]
    fn bootstrap_method_reads_index() {
        let mut info = Vec::new();
        info.extend_from_slice(&2u16.to_be_bytes());
        info.extend_from_slice(&3u16.to_be_bytes());
        info.extend_from_slice(&1u16.to_be_bytes());
        info.extend_from_slice(&4u16.to_be_bytes());
        info.extend_from_slice(&5u16.to_be_bytes());
        info.extend_from_slice(&0u16.to_be_bytes());
        let cf = test_class(
            vec![
                Cp::Unused,
                Cp::Utf8(b"BootstrapMethods".to_vec()),
                Cp::Utf8(b"Class".to_vec()),
                Cp::Utf8(b"Bootstrap".to_vec()),
                Cp::String(5),
                Cp::Utf8(vec![1, 2]),
            ],
            vec![Attribute {
                name_index: 1,
                info,
            }],
        );
        assert_eq!(cf.bootstrap_method(0), Ok((3, vec![4])));
        assert_eq!(cf.bootstrap_method(1), Ok((5, vec![])));
        assert!(cf.bootstrap_method(2).is_err());
    }

    #[test]
    fn record_components_reads_names_and_descriptors() {
        let mut info = Vec::new();
        info.extend_from_slice(&2u16.to_be_bytes());
        info.extend_from_slice(&2u16.to_be_bytes());
        info.extend_from_slice(&3u16.to_be_bytes());
        info.extend_from_slice(&0u16.to_be_bytes());
        info.extend_from_slice(&4u16.to_be_bytes());
        info.extend_from_slice(&5u16.to_be_bytes());
        info.extend_from_slice(&0u16.to_be_bytes());
        let cf = test_class(
            vec![
                Cp::Unused,
                Cp::Utf8(b"Record".to_vec()),
                Cp::Utf8(b"x".to_vec()),
                Cp::Utf8(b"I".to_vec()),
                Cp::Utf8(b"y".to_vec()),
                Cp::Utf8(b"D".to_vec()),
            ],
            vec![Attribute {
                name_index: 1,
                info,
            }],
        );
        assert_eq!(
            cf.record_components(),
            Ok(Some(vec![
                (b"x".to_vec(), b"I".to_vec()),
                (b"y".to_vec(), b"D".to_vec()),
            ]))
        );
    }
}


