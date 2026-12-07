use std::collections::HashMap;

const MAGIC: [u8; 4] = *b"FIBC";
pub const FORMAT_VERSION: u8 = 3;

pub fn test_function_name(name: &str) -> String {
    format!("$test${}", name)
}

pub fn tool_function_name(name: &str) -> String {
    format!("$tool${}", name)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Bytes(Vec<u8>),
    Unit,
    Tensor {
        shape: Vec<usize>,
        data: Vec<f64>,
    },
    Record {
        name: String,
        fields: Vec<(String, Value)>,
    },
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Bool(_) => "bool",
            Self::Str(_) => "str",
            Self::Bytes(_) => "bytes",
            Self::Unit => "unit",
            Self::Tensor { .. } => "tensor",
            Self::Record { .. } => "record",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Push(Value),
    Load(u16),
    Store(u16),
    Pop,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Neg,
    Not,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Jump(usize),
    JumpIfFalse(usize),
    Call {
        name: String,
        argc: u16,
    },
    Ret,
    Trace(String),
    TensorFill {
        dims: Vec<usize>,
    },
    TensorNew {
        dims: Vec<usize>,
    },
    TensorAdd,
    TensorSum,
    TensorShape,
    And,
    Or,
    Assert {
        message: String,
    },
    Check {
        message: String,
    },
    GetField(String),
    CallExtern {
        lib: String,
        symbol: String,
        args: Vec<ExternType>,
        ret: ExternType,
    },
    CallPy {
        module: String,
        symbol: String,
        args: Vec<PyType>,
        ret: PyType,
    },
    Index,
    Slice,
    MakeRecord {
        name: String,
        fields: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternType {
    Int,
    Float,
    Bool,
    Unit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PyType {
    Int,
    Float,
    Bool,
    Unit,
    Str,
    Bytes,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub slots: u16,
    pub code: Vec<Op>,
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub functions: HashMap<String, Function>,
}

pub fn encode(program: &Program) -> Result<Vec<u8>, String> {
    let mut writer = Writer::default();
    writer.bytes(&MAGIC);
    writer.u8(FORMAT_VERSION);
    let mut names: Vec<&String> = program.functions.keys().collect();
    names.sort();
    writer.u16(names.len() as u16);
    for name in names {
        let function = &program.functions[name];
        writer.string(name);
        writer.u16(function.slots);
        writer.u32(function.code.len() as u32);
        for op in &function.code {
            encode_op(&mut writer, op);
        }
    }
    Ok(writer.buf)
}

pub fn decode(bytes: &[u8]) -> Result<Program, String> {
    let mut reader = Reader::new(bytes);
    if reader.bytes(4)? != MAGIC.as_slice() {
        return Err("not a Fi bytecode file (bad magic)".to_string());
    }
    let version = reader.u8()?;
    if version != FORMAT_VERSION {
        return Err(format!("unsupported bytecode version {}", version));
    }
    let count = reader.u16()? as usize;
    let mut functions = HashMap::new();
    for _ in 0..count {
        let name = reader.string()?;
        let slots = reader.u16()?;
        let code_len = reader.u32()? as usize;
        if code_len > reader.bytes.len() {
            return Err("bytecode length exceeds file size".to_string());
        }
        let mut code = Vec::with_capacity(code_len);
        for _ in 0..code_len {
            code.push(decode_op(&mut reader)?);
        }
        let key = name.clone();
        if functions
            .insert(key.clone(), Function { name, slots, code })
            .is_some()
        {
            return Err(format!("duplicate function `{}` in bytecode", key));
        }
    }
    if reader.pos != bytes.len() {
        return Err("trailing bytes after bytecode".to_string());
    }
    Ok(Program { functions })
}

fn encode_op(writer: &mut Writer, op: &Op) {
    match op {
        Op::Push(value) => {
            writer.u8(1);
            encode_value(writer, value);
        }
        Op::Load(slot) => {
            writer.u8(2);
            writer.u16(*slot);
        }
        Op::Store(slot) => {
            writer.u8(3);
            writer.u16(*slot);
        }
        Op::Pop => writer.u8(4),
        Op::Add => writer.u8(5),
        Op::Sub => writer.u8(6),
        Op::Mul => writer.u8(7),
        Op::Div => writer.u8(8),
        Op::Mod => writer.u8(9),
        Op::Neg => writer.u8(10),
        Op::Not => writer.u8(11),
        Op::Eq => writer.u8(12),
        Op::Ne => writer.u8(13),
        Op::Lt => writer.u8(14),
        Op::Le => writer.u8(15),
        Op::Gt => writer.u8(16),
        Op::Ge => writer.u8(17),
        Op::Jump(target) => {
            writer.u8(18);
            writer.u64(*target as u64);
        }
        Op::JumpIfFalse(target) => {
            writer.u8(19);
            writer.u64(*target as u64);
        }
        Op::Call { name, argc } => {
            writer.u8(20);
            writer.string(name);
            writer.u16(*argc);
        }
        Op::Ret => writer.u8(21),
        Op::Trace(message) => {
            writer.u8(22);
            writer.string(message);
        }
        Op::TensorFill { dims } => {
            writer.u8(23);
            writer.u16(dims.len() as u16);
            for dim in dims {
                writer.u64(*dim as u64);
            }
        }
        Op::TensorNew { dims } => {
            writer.u8(24);
            writer.u16(dims.len() as u16);
            for dim in dims {
                writer.u64(*dim as u64);
            }
        }
        Op::TensorAdd => writer.u8(25),
        Op::TensorSum => writer.u8(26),
        Op::TensorShape => writer.u8(27),
        Op::And => writer.u8(28),
        Op::Or => writer.u8(29),
        Op::Assert { message } => {
            writer.u8(30);
            writer.string(message);
        }
        Op::Check { message } => {
            writer.u8(31);
            writer.string(message);
        }
        Op::GetField(name) => {
            writer.u8(32);
            writer.string(name);
        }
        Op::CallExtern {
            lib,
            symbol,
            args,
            ret,
        } => {
            writer.u8(33);
            writer.string(lib);
            writer.string(symbol);
            writer.u16(args.len() as u16);
            for a in args {
                writer.u8(match a {
                    ExternType::Int => 1,
                    ExternType::Float => 2,
                    ExternType::Bool => 3,
                    ExternType::Unit => 4,
                });
            }
            writer.u8(match ret {
                ExternType::Int => 1,
                ExternType::Float => 2,
                ExternType::Bool => 3,
                ExternType::Unit => 4,
            });
        }
        Op::CallPy {
            module,
            symbol,
            args,
            ret,
        } => {
            writer.u8(34);
            writer.string(module);
            writer.string(symbol);
            writer.u16(args.len() as u16);
            for a in args {
                writer.u8(match a {
                    PyType::Int => 1,
                    PyType::Float => 2,
                    PyType::Bool => 3,
                    PyType::Unit => 4,
                    PyType::Str => 5,
                    PyType::Bytes => 6,
                });
            }
            writer.u8(match ret {
                PyType::Int => 1,
                PyType::Float => 2,
                PyType::Bool => 3,
                PyType::Unit => 4,
                PyType::Str => 5,
                PyType::Bytes => 6,
            });
        }
        Op::Index => writer.u8(35),
        Op::Slice => writer.u8(36),
        Op::MakeRecord { name, fields } => {
            writer.u8(37);
            writer.string(name);
            writer.u16(fields.len() as u16);
            for field in fields {
                writer.string(field);
            }
        }
    }
}

fn decode_op(reader: &mut Reader) -> Result<Op, String> {
    match reader.u8()? {
        1 => Ok(Op::Push(decode_value(reader)?)),
        2 => Ok(Op::Load(reader.u16()?)),
        3 => Ok(Op::Store(reader.u16()?)),
        4 => Ok(Op::Pop),
        5 => Ok(Op::Add),
        6 => Ok(Op::Sub),
        7 => Ok(Op::Mul),
        8 => Ok(Op::Div),
        9 => Ok(Op::Mod),
        10 => Ok(Op::Neg),
        11 => Ok(Op::Not),
        12 => Ok(Op::Eq),
        13 => Ok(Op::Ne),
        14 => Ok(Op::Lt),
        15 => Ok(Op::Le),
        16 => Ok(Op::Gt),
        17 => Ok(Op::Ge),
        18 => Ok(Op::Jump(reader.u64()? as usize)),
        19 => Ok(Op::JumpIfFalse(reader.u64()? as usize)),
        20 => {
            let name = reader.string()?;
            let argc = reader.u16()?;
            Ok(Op::Call { name, argc })
        }
        21 => Ok(Op::Ret),
        22 => Ok(Op::Trace(reader.string()?)),
        23 => {
            let len = reader.u16()? as usize;
            let mut dims = Vec::with_capacity(len);
            for _ in 0..len {
                dims.push(reader.u64()? as usize);
            }
            Ok(Op::TensorFill { dims })
        }
        24 => {
            let len = reader.u16()? as usize;
            let mut dims = Vec::with_capacity(len);
            for _ in 0..len {
                dims.push(reader.u64()? as usize);
            }
            Ok(Op::TensorNew { dims })
        }
        25 => Ok(Op::TensorAdd),
        26 => Ok(Op::TensorSum),
        27 => Ok(Op::TensorShape),
        28 => Ok(Op::And),
        29 => Ok(Op::Or),
        30 => Ok(Op::Assert {
            message: reader.string()?,
        }),
        31 => Ok(Op::Check {
            message: reader.string()?,
        }),
        32 => Ok(Op::GetField(reader.string()?)),
        33 => {
            let lib = reader.string()?;
            let symbol = reader.string()?;
            let args = decode_extern_args(reader)?;
            let ret = decode_extern_type(reader)?;
            Ok(Op::CallExtern {
                lib,
                symbol,
                args,
                ret,
            })
        }
        34 => {
            let module = reader.string()?;
            let symbol = reader.string()?;
            let args = decode_py_args(reader)?;
            let ret = decode_py_type(reader)?;
            Ok(Op::CallPy {
                module,
                symbol,
                args,
                ret,
            })
        }
        35 => Ok(Op::Index),
        36 => Ok(Op::Slice),
        37 => {
            let name = reader.string()?;
            let len = reader.u16()? as usize;
            let mut fields = Vec::with_capacity(len);
            for _ in 0..len {
                fields.push(reader.string()?);
            }
            Ok(Op::MakeRecord { name, fields })
        }
        other => Err(format!("unknown opcode {}", other)),
    }
}

fn decode_extern_args(reader: &mut Reader) -> Result<Vec<ExternType>, String> {
    let len = reader.u16()? as usize;
    let mut args = Vec::with_capacity(len);
    for _ in 0..len {
        args.push(decode_extern_type(reader)?);
    }
    Ok(args)
}

fn decode_extern_type(reader: &mut Reader) -> Result<ExternType, String> {
    match reader.u8()? {
        1 => Ok(ExternType::Int),
        2 => Ok(ExternType::Float),
        3 => Ok(ExternType::Bool),
        4 => Ok(ExternType::Unit),
        other => Err(format!("unknown extern type {}", other)),
    }
}

fn decode_py_args(reader: &mut Reader) -> Result<Vec<PyType>, String> {
    let len = reader.u16()? as usize;
    let mut args = Vec::with_capacity(len);
    for _ in 0..len {
        args.push(decode_py_type(reader)?);
    }
    Ok(args)
}

fn decode_py_type(reader: &mut Reader) -> Result<PyType, String> {
    match reader.u8()? {
        1 => Ok(PyType::Int),
        2 => Ok(PyType::Float),
        3 => Ok(PyType::Bool),
        4 => Ok(PyType::Unit),
        5 => Ok(PyType::Str),
        6 => Ok(PyType::Bytes),
        other => Err(format!("unknown python type {}", other)),
    }
}

fn encode_value(writer: &mut Writer, value: &Value) {
    match value {
        Value::Int(v) => {
            writer.u8(1);
            writer.i64(*v);
        }
        Value::Float(v) => {
            writer.u8(2);
            writer.f64(*v);
        }
        Value::Bool(v) => {
            writer.u8(3);
            writer.u8(u8::from(*v));
        }
        Value::Str(v) => {
            writer.u8(4);
            writer.string(v);
        }
        Value::Bytes(v) => {
            writer.u8(8);
            writer.u32(v.len() as u32);
            writer.bytes(v);
        }
        Value::Unit => writer.u8(5),
        Value::Tensor { shape, data } => {
            writer.u8(6);
            writer.u16(shape.len() as u16);
            for dim in shape {
                writer.u64(*dim as u64);
            }
            writer.u32(data.len() as u32);
            for item in data {
                writer.f64(*item);
            }
        }
        Value::Record { name, fields } => {
            writer.u8(7);
            writer.string(name);
            writer.u16(fields.len() as u16);
            for (field_name, value) in fields {
                writer.string(field_name);
                encode_value(writer, value);
            }
        }
    }
}

fn decode_value(reader: &mut Reader) -> Result<Value, String> {
    match reader.u8()? {
        1 => Ok(Value::Int(reader.i64()?)),
        2 => Ok(Value::Float(reader.f64()?)),
        3 => Ok(Value::Bool(reader.u8()? != 0)),
        4 => Ok(Value::Str(reader.string()?)),
        5 => Ok(Value::Unit),
        6 => {
            let shape_len = reader.u16()? as usize;
            let mut shape = Vec::with_capacity(shape_len);
            for _ in 0..shape_len {
                shape.push(reader.u64()? as usize);
            }
            let data_len = reader.u32()? as usize;
            let mut data = Vec::with_capacity(data_len);
            for _ in 0..data_len {
                data.push(reader.f64()?);
            }
            Ok(Value::Tensor { shape, data })
        }
        7 => {
            let name = reader.string()?;
            let len = reader.u16()? as usize;
            let mut fields = Vec::with_capacity(len);
            for _ in 0..len {
                let field_name = reader.string()?;
                fields.push((field_name, decode_value(reader)?));
            }
            Ok(Value::Record { name, fields })
        }
        8 => {
            let len = reader.u32()? as usize;
            Ok(Value::Bytes(reader.bytes(len)?.to_vec()))
        }
        other => Err(format!("unknown value tag {}", other)),
    }
}

#[derive(Default)]
struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    fn u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    fn u16(&mut self, value: u16) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn i64(&mut self, value: i64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn f64(&mut self, value: f64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn string(&mut self, value: &str) {
        self.u32(value.len() as u32);
        self.bytes(value.as_bytes());
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| "bytecode offset overflow".to_string())?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| "unexpected end of bytecode".to_string())?;
        self.pos = end;
        Ok(slice)
    }

    fn bytes(&mut self, len: usize) -> Result<&'a [u8], String> {
        self.take(len)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        let bytes: [u8; 2] = self.take(2)?.try_into().unwrap();
        Ok(u16::from_le_bytes(bytes))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let bytes: [u8; 4] = self.take(4)?.try_into().unwrap();
        Ok(u32::from_le_bytes(bytes))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let bytes: [u8; 8] = self.take(8)?.try_into().unwrap();
        Ok(u64::from_le_bytes(bytes))
    }

    fn i64(&mut self) -> Result<i64, String> {
        Ok(self.u64()? as i64)
    }

    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_bits(self.u64()?))
    }

    fn string(&mut self) -> Result<String, String> {
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| "invalid UTF-8 in bytecode".to_string())
    }
}

pub fn disassemble(program: &Program) -> String {
    let mut out = String::new();
    let mut names: Vec<&String> = program.functions.keys().collect();
    names.sort();
    for name in names {
        let function = &program.functions[name];
        out.push_str(&format!(
            "fn {} (slots={}):\n",
            function.name, function.slots
        ));
        for (index, op) in function.code.iter().enumerate() {
            out.push_str(&format!("  {:04}: {:?}\n", index, op));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut program = Program::default();
        program.functions.insert(
            "main".to_string(),
            Function {
                name: "main".to_string(),
                slots: 1,
                code: vec![
                    Op::Push(Value::Int(7)),
                    Op::Store(0),
                    Op::Load(0),
                    Op::Assert {
                        message: "seven".to_string(),
                    },
                    Op::Check {
                        message: "checked".to_string(),
                    },
                    Op::Push(Value::Record {
                        name: "Person".to_string(),
                        fields: vec![("name".to_string(), Value::Str("Ada".to_string()))],
                    }),
                    Op::GetField("name".to_string()),
                    Op::Ret,
                ],
            },
        );
        let bytes = encode(&program).unwrap();
        let decoded = decode(&bytes).unwrap();
        assert_eq!(
            decoded.functions["main"].code,
            program.functions["main"].code
        );
    }

    #[test]
    fn roundtrips_bytes_value() {
        let mut program = Program::default();
        program.functions.insert(
            "main".to_string(),
            Function {
                name: "main".to_string(),
                slots: 0,
                code: vec![
                    Op::Push(Value::Bytes(vec![0u8, 255u8, 10u8, 65u8])),
                    Op::Ret,
                ],
            },
        );
        let bytes = encode(&program).unwrap();
        let decoded = decode(&bytes).unwrap();
        assert_eq!(
            decoded.functions["main"].code,
            program.functions["main"].code
        );
        assert!(decode(&bytes).unwrap().functions["main"].code.iter().any(
            |op| matches!(op, Op::Push(Value::Bytes(v)) if *v == vec![0u8, 255u8, 10u8, 65u8])
        ));
    }

    #[test]
    fn rejects_bad_magic() {
        assert!(decode(b"NOPE").is_err());
    }

    #[test]
    fn encodes_current_format_version() {
        let mut program = Program::default();
        program.functions.insert(
            "main".to_string(),
            Function {
                name: "main".to_string(),
                slots: 0,
                code: vec![Op::Ret],
            },
        );
        let bytes = encode(&program).unwrap();
        assert_eq!(bytes[4], FORMAT_VERSION);
        assert!(decode(&bytes).is_ok());
    }

    #[test]
    fn rejects_unsupported_version() {
        let mut program = Program::default();
        program.functions.insert(
            "main".to_string(),
            Function {
                name: "main".to_string(),
                slots: 0,
                code: vec![Op::Ret],
            },
        );
        let mut bytes = encode(&program).unwrap();
        bytes[4] = FORMAT_VERSION.wrapping_add(1);
        let error = decode(&bytes).unwrap_err();
        assert!(error.contains("unsupported bytecode version"), "{}", error);
    }

    #[test]
    fn rejects_trailing_bytes() {
        let mut program = Program::default();
        program.functions.insert(
            "main".to_string(),
            Function {
                name: "main".to_string(),
                slots: 0,
                code: vec![Op::Ret],
            },
        );
        let mut bytes = encode(&program).unwrap();
        bytes.push(0);
        let error = decode(&bytes).unwrap_err();
        assert!(error.contains("trailing bytes"), "{}", error);
    }
}
