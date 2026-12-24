#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Void,
    Boolean,
    Byte,
    Char,
    Short,
    Int,
    Long,
    Float,
    Double,
    Ref,
}

impl Kind {
    pub fn width(self) -> usize {
        match self {
            Kind::Void => 0,
            Kind::Long | Kind::Double => 2,
            _ => 1,
        }
    }

    pub fn is_ref(self) -> bool {
        self == Kind::Ref
    }

    pub fn native_type(self) -> &'static str {
        match self {
            Kind::Void => "()",
            Kind::Boolean => "u8",
            Kind::Byte => "i8",
            Kind::Char => "u16",
            Kind::Short => "i16",
            Kind::Int => "i32",
            Kind::Long => "i64",
            Kind::Float => "f32",
            Kind::Double => "f64",
            Kind::Ref => "jobject",
        }
    }

    pub fn return_opcode(self) -> u8 {
        match self {
            Kind::Void => 0xb1,
            Kind::Boolean | Kind::Byte | Kind::Char | Kind::Short | Kind::Int => 0xac,
            Kind::Long => 0xad,
            Kind::Float => 0xae,
            Kind::Double => 0xaf,
            Kind::Ref => 0xb0,
        }
    }

    pub fn load_opcode(self) -> u8 {
        match self {
            Kind::Long => 0x16,
            Kind::Float => 0x17,
            Kind::Double => 0x18,
            Kind::Ref => 0x19,
            _ => 0x15,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Ty {
    pub kind: Kind,
    pub raw: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct MethodDesc {
    pub params: Vec<Ty>,
    pub ret: Ty,
    pub param_width: usize,
}

fn parse_one(desc: &[u8], pos: &mut usize) -> Result<Ty, String> {
    if *pos >= desc.len() {
        return Err("truncated descriptor".to_string());
    }
    let start = *pos;
    let kind = match desc[*pos] {
        b'Z' => {
            *pos += 1;
            Kind::Boolean
        }
        b'B' => {
            *pos += 1;
            Kind::Byte
        }
        b'C' => {
            *pos += 1;
            Kind::Char
        }
        b'S' => {
            *pos += 1;
            Kind::Short
        }
        b'I' => {
            *pos += 1;
            Kind::Int
        }
        b'J' => {
            *pos += 1;
            Kind::Long
        }
        b'F' => {
            *pos += 1;
            Kind::Float
        }
        b'D' => {
            *pos += 1;
            Kind::Double
        }
        b'V' => {
            *pos += 1;
            Kind::Void
        }
        b'L' => {
            *pos += 1;
            while *pos < desc.len() && desc[*pos] != b';' {
                *pos += 1;
            }
            if *pos >= desc.len() {
                return Err("unterminated object descriptor".to_string());
            }
            *pos += 1;
            Kind::Ref
        }
        b'[' => {
            while *pos < desc.len() && desc[*pos] == b'[' {
                *pos += 1;
            }
            if *pos >= desc.len() {
                return Err("truncated array descriptor".to_string());
            }
            if desc[*pos] == b'L' {
                *pos += 1;
                while *pos < desc.len() && desc[*pos] != b';' {
                    *pos += 1;
                }
                if *pos >= desc.len() {
                    return Err("unterminated array descriptor".to_string());
                }
            }
            *pos += 1;
            Kind::Ref
        }
        other => return Err(format!("invalid descriptor character {:?}", other as char)),
    };
    Ok(Ty {
        kind,
        raw: desc[start..*pos].to_vec(),
    })
}

pub fn parse_field_descriptor(desc: &[u8]) -> Result<Ty, String> {
    let mut pos = 0;
    let ty = parse_one(desc, &mut pos)?;
    if pos != desc.len() {
        return Err("trailing bytes in field descriptor".to_string());
    }
    if ty.kind == Kind::Void {
        return Err("void field descriptor".to_string());
    }
    Ok(ty)
}

pub fn parse_method_descriptor(desc: &[u8]) -> Result<MethodDesc, String> {
    if desc.first() != Some(&b'(') {
        return Err("method descriptor must start with '('".to_string());
    }
    let mut pos = 1;
    let mut params = Vec::new();
    let mut param_width = 0;
    while pos < desc.len() && desc[pos] != b')' {
        let ty = parse_one(desc, &mut pos)?;
        if ty.kind == Kind::Void {
            return Err("void parameter".to_string());
        }
        param_width += ty.kind.width();
        params.push(ty);
    }
    if pos >= desc.len() || desc[pos] != b')' {
        return Err("unterminated parameter list".to_string());
    }
    pos += 1;
    let ret = parse_one(desc, &mut pos)?;
    if pos != desc.len() {
        return Err("trailing bytes in method descriptor".to_string());
    }
    Ok(MethodDesc {
        params,
        ret,
        param_width,
    })
}

pub fn hidden_descriptor(class_name: &[u8], original_desc: &[u8], is_static: bool) -> Result<Vec<u8>, String> {
    let md = parse_method_descriptor(original_desc)?;
    let end = original_desc
        .iter()
        .position(|&b| b == b')')
        .ok_or_else(|| "bad method descriptor".to_string())?;
    let mut out = Vec::new();
    out.push(b'(');
    if !is_static {
        out.push(b'L');
        out.extend_from_slice(class_name);
        out.push(b';');
    }
    out.extend_from_slice(&original_desc[1..=end]);
    out.extend_from_slice(&md.ret.raw);
    Ok(out)
}
