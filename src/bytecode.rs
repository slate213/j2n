#[allow(dead_code)]
#[derive(Clone, Debug)]
pub enum InsnKind {
    Simple,
    U8(u8),
    I8(i8),
    U16(u16),
    I16(i16),
    Local { idx: u16 },
    Iinc { idx: u16, delta: i16 },
    Branch { target: usize },
    TableSwitch { default: usize, low: i32, high: i32, targets: Vec<usize> },
    LookupSwitch { default: usize, pairs: Vec<(i32, usize)> },
    InvokeInterface { index: u16 },
    InvokeDynamic { index: u16 },
    MultiANewArray { index: u16, dims: u8 },
}

#[derive(Clone, Debug)]
pub struct Insn {
    pub pc: usize,
    pub op: u8,
    pub kind: InsnKind,
}

fn read_u8(code: &[u8], pos: usize) -> Result<u8, String> {
    code.get(pos)
        .copied()
        .ok_or_else(|| format!("truncated bytecode at {}", pos))
}

fn read_u16(code: &[u8], pos: usize) -> Result<u16, String> {
    if pos + 2 > code.len() {
        return Err(format!("truncated bytecode at {}", pos));
    }
    Ok(u16::from_be_bytes([code[pos], code[pos + 1]]))
}

fn read_i16(code: &[u8], pos: usize) -> Result<i16, String> {
    Ok(read_u16(code, pos)? as i16)
}

fn read_i32(code: &[u8], pos: usize) -> Result<i32, String> {
    if pos + 4 > code.len() {
        return Err(format!("truncated bytecode at {}", pos));
    }
    Ok(i32::from_be_bytes([
        code[pos],
        code[pos + 1],
        code[pos + 2],
        code[pos + 3],
    ]))
}

fn abs_target(pc: usize, off: i32, code_len: usize) -> Result<usize, String> {
    let t = pc as i64 + off as i64;
    if t < 0 || t >= code_len as i64 {
        return Err(format!("branch target out of range at pc {}", pc));
    }
    Ok(t as usize)
}

pub fn decode(code: &[u8]) -> Result<Vec<Insn>, String> {
    let mut out = Vec::new();
    let mut pc = 0usize;
    while pc < code.len() {
        let mut op = code[pc];
        let (kind, len) = match op {
            0x00..=0x0f => (InsnKind::Simple, 1),
            0x10 => (InsnKind::I8(read_u8(code, pc + 1)? as i8), 2),
            0x11 => (InsnKind::I16(read_i16(code, pc + 1)?), 3),
            0x12 => (InsnKind::U8(read_u8(code, pc + 1)?), 2),
            0x13 | 0x14 => (InsnKind::U16(read_u16(code, pc + 1)?), 3),
            0x15..=0x19 => (
                InsnKind::Local {
                    idx: read_u8(code, pc + 1)? as u16,
                },
                2,
            ),
            0x1a..=0x2d => (
                InsnKind::Local {
                    idx: ((op - 0x1a) % 4) as u16,
                },
                1,
            ),
            0x2e..=0x35 => (InsnKind::Simple, 1),
            0x36..=0x3a => (
                InsnKind::Local {
                    idx: read_u8(code, pc + 1)? as u16,
                },
                2,
            ),
            0x3b..=0x4e => (
                InsnKind::Local {
                    idx: ((op - 0x3b) % 4) as u16,
                },
                1,
            ),
            0x4f..=0x83 => (InsnKind::Simple, 1),
            0x84 => (
                InsnKind::Iinc {
                    idx: read_u8(code, pc + 1)? as u16,
                    delta: read_i8(code, pc + 2)? as i16,
                },
                3,
            ),
            0x85..=0x98 => (InsnKind::Simple, 1),
            0x99..=0xa8 => (
                InsnKind::Branch {
                    target: abs_target(pc, read_i16(code, pc + 1)? as i32, code.len())?,
                },
                3,
            ),
            0xa9 => (
                InsnKind::Local {
                    idx: read_u8(code, pc + 1)? as u16,
                },
                2,
            ),
            0xaa => {
                let pad = (4 - ((pc + 1) % 4)) % 4;
                let base = pc + 1 + pad;
                let default = read_i32(code, base)?;
                let low = read_i32(code, base + 4)?;
                let high = read_i32(code, base + 8)?;
                if high < low {
                    return Err(format!("bad tableswitch at pc {}", pc));
                }
                let count = (high as i64 - low as i64 + 1) as usize;
                let end = base + 12 + count * 4;
                if end > code.len() {
                    return Err(format!("truncated tableswitch at pc {}", pc));
                }
                let mut targets = Vec::with_capacity(count);
                for i in 0..count {
                    let off = read_i32(code, base + 12 + i * 4)?;
                    targets.push(abs_target(pc, off, code.len())?);
                }
                (
                    InsnKind::TableSwitch {
                        default: abs_target(pc, default, code.len())?,
                        low,
                        high,
                        targets,
                    },
                    end - pc,
                )
            }
            0xab => {
                let pad = (4 - ((pc + 1) % 4)) % 4;
                let base = pc + 1 + pad;
                let default = read_i32(code, base)?;
                let n = read_i32(code, base + 4)?;
                if n < 0 {
                    return Err(format!("bad lookupswitch at pc {}", pc));
                }
                let n = n as usize;
                let end = base + 8 + n * 8;
                if end > code.len() {
                    return Err(format!("truncated lookupswitch at pc {}", pc));
                }
                let mut pairs = Vec::with_capacity(n);
                for i in 0..n {
                    let key = read_i32(code, base + 8 + i * 8)?;
                    let off = read_i32(code, base + 12 + i * 8)?;
                    pairs.push((key, abs_target(pc, off, code.len())?));
                }
                (
                    InsnKind::LookupSwitch {
                        default: abs_target(pc, default, code.len())?,
                        pairs,
                    },
                    end - pc,
                )
            }
            0xac..=0xb1 => (InsnKind::Simple, 1),
            0xb2..=0xb8 | 0xbb | 0xbd | 0xc0 | 0xc1 => {
                (InsnKind::U16(read_u16(code, pc + 1)?), 3)
            }
            0xb9 => (
                InsnKind::InvokeInterface {
                    index: read_u16(code, pc + 1)?,
                },
                5,
            ),
            0xba => (
                InsnKind::InvokeDynamic {
                    index: read_u16(code, pc + 1)?,
                },
                5,
            ),
            0xbc => (InsnKind::U8(read_u8(code, pc + 1)?), 2),
            0xbe | 0xbf | 0xc2 | 0xc3 => (InsnKind::Simple, 1),
            0xc4 => {
                let sub = read_u8(code, pc + 1)?;
                op = sub;
                match sub {
                    0x84 => (
                        InsnKind::Iinc {
                            idx: read_u16(code, pc + 2)?,
                            delta: read_i16(code, pc + 4)?,
                        },
                        6,
                    ),
                    0x15..=0x19 | 0x36..=0x3a | 0xa9 => (
                        InsnKind::Local {
                            idx: read_u16(code, pc + 2)?,
                        },
                        4,
                    ),
                    _ => return Err(format!("bad wide sub-opcode {:#x} at pc {}", sub, pc)),
                }
            }
            0xc5 => (
                InsnKind::MultiANewArray {
                    index: read_u16(code, pc + 1)?,
                    dims: read_u8(code, pc + 3)?,
                },
                4,
            ),
            0xc6..=0xc7 => (
                InsnKind::Branch {
                    target: abs_target(pc, read_i16(code, pc + 1)? as i32, code.len())?,
                },
                3,
            ),
            0xc8..=0xc9 => (
                InsnKind::Branch {
                    target: abs_target(pc, read_i32(code, pc + 1)?, code.len())?,
                },
                5,
            ),
            other => return Err(format!("unsupported opcode {:#x} at pc {}", other, pc)),
        };
        if pc + len > code.len() {
            return Err(format!("truncated instruction at pc {}", pc));
        }
        out.push(Insn { pc, op, kind });
        pc += len;
    }
    Ok(out)
}

fn read_i8(code: &[u8], pos: usize) -> Result<i8, String> {
    Ok(read_u8(code, pos)? as i8)
}
