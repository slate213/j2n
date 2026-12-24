const ACC_PUBLIC: u16 = 0x0001;
const ACC_PRIVATE: u16 = 0x0002;
const ACC_STATIC: u16 = 0x0008;
const ACC_FINAL: u16 = 0x0010;
const ACC_SUPER: u16 = 0x0020;

fn mutf8(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for unit in text.encode_utf16() {
        if unit != 0 && unit < 0x80 {
            out.push(unit as u8);
        } else if unit < 0x800 {
            out.push(0xc0 | ((unit >> 6) as u8));
            out.push(0x80 | ((unit & 0x3f) as u8));
        } else {
            out.push(0xe0 | ((unit >> 12) as u8));
            out.push(0x80 | (((unit >> 6) & 0x3f) as u8));
            out.push(0x80 | ((unit & 0x3f) as u8));
        }
    }
    out
}

struct Pool {
    entries: Vec<Vec<u8>>,
}

impl Pool {
    fn new() -> Self {
        Pool {
            entries: Vec::new(),
        }
    }

    fn add(&mut self, tag: u8, body: Vec<u8>) -> u16 {
        let mut entry = Vec::with_capacity(body.len() + 1);
        entry.push(tag);
        entry.extend_from_slice(&body);
        self.entries.push(entry);
        self.entries.len() as u16
    }

    fn utf8(&mut self, text: &str) -> u16 {
        let bytes = mutf8(text);
        let mut body = Vec::with_capacity(bytes.len() + 2);
        body.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        body.extend_from_slice(&bytes);
        self.add(1, body)
    }

    fn class(&mut self, name: &str) -> u16 {
        let name = self.utf8(name);
        self.add(7, name.to_be_bytes().to_vec())
    }

    fn string(&mut self, text: &str) -> u16 {
        let utf8 = self.utf8(text);
        self.add(8, utf8.to_be_bytes().to_vec())
    }

    fn name_type(&mut self, name: &str, descriptor: &str) -> u16 {
        let name = self.utf8(name);
        let descriptor = self.utf8(descriptor);
        self.add(12, [name.to_be_bytes(), descriptor.to_be_bytes()].concat())
    }

    fn method_ref(&mut self, class: u16, name: &str, descriptor: &str) -> u16 {
        let name_type = self.name_type(name, descriptor);
        self.add(10, [class.to_be_bytes(), name_type.to_be_bytes()].concat())
    }

    fn interface_method_ref(&mut self, class: u16, name: &str, descriptor: &str) -> u16 {
        let name_type = self.name_type(name, descriptor);
        self.add(11, [class.to_be_bytes(), name_type.to_be_bytes()].concat())
    }

    fn field_ref(&mut self, class: u16, name: &str, descriptor: &str) -> u16 {
        let name_type = self.name_type(name, descriptor);
        self.add(9, [class.to_be_bytes(), name_type.to_be_bytes()].concat())
    }

    fn write(self, out: &mut Vec<u8>) {
        out.extend_from_slice(&((self.entries.len() + 1) as u16).to_be_bytes());
        for entry in self.entries {
            out.extend_from_slice(&entry);
        }
    }
}

struct Code {
    bytes: Vec<u8>,
    exceptions: Vec<(u16, u16, u16, u16)>,
    max_stack: u16,
    max_locals: u16,
}

impl Code {
    fn new(max_stack: u16, max_locals: u16) -> Self {
        Code {
            bytes: Vec::new(),
            exceptions: Vec::new(),
            max_stack,
            max_locals,
        }
    }

    fn op(&mut self, op: u8) {
        self.bytes.push(op);
    }

    fn u2(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_be_bytes());
    }

    fn ldc(&mut self, index: u16) {
        if index <= 0xff {
            self.bytes.push(0x12);
            self.bytes.push(index as u8);
        } else {
            self.bytes.push(0x13);
            self.u2(index);
        }
    }

    fn invoke(&mut self, op: u8, index: u16) {
        self.bytes.push(op);
        self.u2(index);
    }

    fn invoke_interface(&mut self, index: u16, count: u8) {
        self.bytes.push(0xb9);
        self.u2(index);
        self.bytes.push(count);
        self.bytes.push(0);
    }
}

struct Method {
    access: u16,
    name: u16,
    descriptor: u16,
    code: Option<Code>,
}

fn write_method(out: &mut Vec<u8>, code_name: u16, method: &Method) {
    out.extend_from_slice(&method.access.to_be_bytes());
    out.extend_from_slice(&method.name.to_be_bytes());
    out.extend_from_slice(&method.descriptor.to_be_bytes());
    let code = match &method.code {
        Some(code) => code,
        None => {
            out.extend_from_slice(&0u16.to_be_bytes());
            return;
        }
    };
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&code_name.to_be_bytes());

    let mut info = Vec::new();
    info.extend_from_slice(&code.max_stack.to_be_bytes());
    info.extend_from_slice(&code.max_locals.to_be_bytes());
    info.extend_from_slice(&(code.bytes.len() as u32).to_be_bytes());
    info.extend_from_slice(&code.bytes);
    info.extend_from_slice(&(code.exceptions.len() as u16).to_be_bytes());
    for (start, end, handler, catch_type) in &code.exceptions {
        info.extend_from_slice(&start.to_be_bytes());
        info.extend_from_slice(&end.to_be_bytes());
        info.extend_from_slice(&handler.to_be_bytes());
        info.extend_from_slice(&catch_type.to_be_bytes());
    }
    info.extend_from_slice(&0u16.to_be_bytes());

    out.extend_from_slice(&(info.len() as u32).to_be_bytes());
    out.extend_from_slice(&info);
}

fn write_class(pool: Pool, this_class: u16, super_class: u16, code_name: u16, methods: &[Method]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0xCAFEBABEu32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&49u16.to_be_bytes());
    pool.write(&mut out);
    out.extend_from_slice(&(ACC_PUBLIC | ACC_FINAL | ACC_SUPER).to_be_bytes());
    out.extend_from_slice(&this_class.to_be_bytes());
    out.extend_from_slice(&super_class.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&(methods.len() as u16).to_be_bytes());
    for method in methods {
        write_method(&mut out, code_name, method);
    }
    out.extend_from_slice(&0u16.to_be_bytes());
    out
}

fn base_pool() -> (Pool, u16, u16, u16) {
    let mut pool = Pool::new();
    let loader = pool.class("dev/j2n/Loader");
    let object = pool.class("java/lang/Object");
    let code_name = pool.utf8("Code");
    (pool, loader, object, code_name)
}

fn base_methods(pool: &mut Pool, object_init: u16, ensure_name: u16, clinit_name: u16, clinit: Code) -> Vec<Method> {
    let init_name = pool.utf8("<init>");
    let void_desc = pool.utf8("()V");
    let mut ctor = Code::new(1, 1);
    ctor.op(0x2a);
    ctor.invoke(0xb7, object_init);
    ctor.op(0xb1);

    let mut ensure = Code::new(0, 0);
    ensure.op(0xb1);

    vec![
        Method {
            access: ACC_PRIVATE,
            name: init_name,
            descriptor: void_desc,
            code: Some(ctor),
        },
        Method {
            access: ACC_PUBLIC | ACC_STATIC,
            name: ensure_name,
            descriptor: void_desc,
            code: Some(ensure),
        },
        Method {
            access: ACC_STATIC,
            name: clinit_name,
            descriptor: void_desc,
            code: Some(clinit),
        },
    ]
}

fn add_bootstrap_main(pool: &mut Pool, methods: &mut Vec<Method>, original_main: &str) {
    let main_name = pool.utf8("main");
    let main_desc = pool.utf8("([Ljava/lang/String;)V");
    let orig_str = pool.string(original_main);
    let loader_cls = pool.class("dev/j2n/Loader");
    let class_cls = pool.class("java/lang/Class");
    let object_cls = pool.class("java/lang/Object");
    let string_cls = pool.class("[Ljava/lang/String;");
    let method_cls = pool.class("java/lang/reflect/Method");
    let ite_cls = pool.class("java/lang/reflect/InvocationTargetException");

    let ensure_ref = pool.method_ref(loader_cls, "ensure", "()V");
    let for_name = pool.method_ref(class_cls, "forName", "(Ljava/lang/String;)Ljava/lang/Class;");
    let get_method = pool.method_ref(
        class_cls,
        "getMethod",
        "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;",
    );
    let invoke = pool.method_ref(
        method_cls,
        "invoke",
        "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;",
    );
    let get_cause = pool.method_ref(ite_cls, "getCause", "()Ljava/lang/Throwable;");

    let mut code = Code::new(10, 4);
    code.invoke(0xb8, ensure_ref);
    code.ldc(orig_str);
    code.invoke(0xb8, for_name);
    code.op(0x4c);
    code.op(0x2b);
    code.ldc(pool.string("main"));
    code.op(0x04);
    code.invoke(0xbd, class_cls);
    code.op(0x59);
    code.op(0x03);
    code.ldc(string_cls);
    code.op(0x53);
    code.invoke(0xb6, get_method);
    code.op(0x01);
    code.op(0x04);
    code.invoke(0xbd, object_cls);
    code.op(0x59);
    code.op(0x03);
    code.op(0x2a);
    code.op(0x53);
    code.invoke(0xb6, invoke);
    code.op(0x57);
    code.op(0xb1);

    let try_end = code.bytes.len() as u16;
    let handler = code.bytes.len() as u16;
    code.op(0x4e);
    code.op(0x2d);
    code.invoke(0xb6, get_cause);
    code.op(0xbf);
    code.exceptions.push((0, try_end, handler, ite_cls));

    methods.push(Method {
        access: ACC_PUBLIC | ACC_STATIC,
        name: main_name,
        descriptor: main_desc,
        code: Some(code),
    });
}

pub fn embedded_loader(lib_entry: &str, suffix: &str, original_main: Option<&str>) -> Vec<u8> {
    let (mut pool, loader_class, object, code_name) = base_pool();
    let object_init = pool.method_ref(object, "<init>", "()V");
    let ensure_name = pool.utf8("ensure");
    let clinit_name = pool.utf8("<clinit>");

    let class_class = pool.class("java/lang/Class");
    let input_stream = pool.class("java/io/InputStream");
    let files = pool.class("java/nio/file/Files");
    let path = pool.class("java/nio/file/Path");
    let copy_option = pool.class("java/nio/file/CopyOption");
    let standard_copy_option = pool.class("java/nio/file/StandardCopyOption");
    let file_attribute = pool.class("java/nio/file/attribute/FileAttribute");
    let throwable = pool.class("java/lang/Throwable");
    let error_class = pool.class("java/lang/ExceptionInInitializerError");
    let system = pool.class("java/lang/System");

    let get_resource = pool.method_ref(
        class_class,
        "getResourceAsStream",
        "(Ljava/lang/String;)Ljava/io/InputStream;",
    );
    let create_temp = pool.method_ref(
        files,
        "createTempFile",
        "(Ljava/lang/String;Ljava/lang/String;[Ljava/nio/file/attribute/FileAttribute;)Ljava/nio/file/Path;",
    );
    let replace_existing = pool.field_ref(
        standard_copy_option,
        "REPLACE_EXISTING",
        "Ljava/nio/file/StandardCopyOption;",
    );
    let copy = pool.method_ref(
        files,
        "copy",
        "(Ljava/io/InputStream;Ljava/nio/file/Path;[Ljava/nio/file/CopyOption;)J",
    );
    let close = pool.method_ref(input_stream, "close", "()V");
    let to_string = pool.interface_method_ref(path, "toString", "()Ljava/lang/String;");
    let load = pool.method_ref(system, "load", "(Ljava/lang/String;)V");
    let error_init = pool.method_ref(
        error_class,
        "<init>",
        "(Ljava/lang/Throwable;)V",
    );

    let resource = format!("/{}", lib_entry.trim_start_matches('/'));
    let entry_str = pool.string(&resource);
    let prefix_str = pool.string("j2n-");
    let suffix_str = pool.string(suffix);

    let mut code = Code::new(6, 3);
    code.ldc(loader_class);
    code.ldc(entry_str);
    code.invoke(0xb6, get_resource);
    code.op(0x4b);
    code.ldc(prefix_str);
    code.ldc(suffix_str);
    code.op(0x03);
    code.invoke(0xbd, file_attribute);
    code.invoke(0xb8, create_temp);
    code.op(0x4c);
    code.op(0x2a);
    code.op(0x2b);
    code.op(0x04);
    code.invoke(0xbd, copy_option);
    code.op(0x59);
    code.op(0x03);
    code.invoke(0xb2, replace_existing);
    code.op(0x53);
    code.invoke(0xb8, copy);
    code.op(0x58);
    code.op(0x2a);
    code.invoke(0xb6, close);
    code.op(0x2b);
    code.invoke_interface(to_string, 1);
    code.invoke(0xb8, load);
    code.op(0xb1);

    let try_end = code.bytes.len() as u16;
    let handler = code.bytes.len() as u16;
    code.op(0x4d);
    code.invoke(0xbb, error_class);
    code.op(0x59);
    code.op(0x2c);
    code.invoke(0xb7, error_init);
    code.op(0xbf);
    code.exceptions.push((0, try_end, handler, throwable));

    let mut methods = base_methods(&mut pool, object_init, ensure_name, clinit_name, code);
    if let Some(main) = original_main {
        add_bootstrap_main(&mut pool, &mut methods, main);
    }
    write_class(pool, loader_class, object, code_name, &methods)
}

pub fn plain_loader(lib_name: &str, original_main: Option<&str>) -> Vec<u8> {
    let (mut pool, loader_class, object, code_name) = base_pool();
    let object_init = pool.method_ref(object, "<init>", "()V");
    let ensure_name = pool.utf8("ensure");
    let clinit_name = pool.utf8("<clinit>");
    let system = pool.class("java/lang/System");
    let load_library = pool.method_ref(system, "loadLibrary", "(Ljava/lang/String;)V");
    let name_str = pool.string(lib_name);

    let mut code = Code::new(1, 0);
    code.ldc(name_str);
    code.invoke(0xb8, load_library);
    code.op(0xb1);

    let mut methods = base_methods(&mut pool, object_init, ensure_name, clinit_name, code);
    if let Some(main) = original_main {
        add_bootstrap_main(&mut pool, &mut methods, main);
    }
    write_class(pool, loader_class, object, code_name, &methods)
}

