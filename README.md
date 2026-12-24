<h1 align="center">j2n</h1>
<p align="center">
  Java Bytecode to Native JNI Compiler — Written in Rust
</p>

j2n transforms compiled Java `.jar` archives into native JNI code and shared libraries. Java methods are translated to Rust, compiled with `rustc` into a platform shared library, embedded in the jar, and loaded automatically at runtime.

## Features

- [x] `.jar` archive support
- [x] Java bytecode parsing (class file versions 45–200, including Java 8–25)
- [x] JNI code generation
- [x] Native shared library generation
- [x] Java method transformation
- [ ] Native obfuscation (not planned)
- [x] Cross-platform compilation (target follows the selected `rustc` host triple)
- [x] Whitelist, blacklist and annotation-based method filtering
- [x] Modular jar support (`module-info.class` includes the minimal loader package)
- [x] GUI (`--gui`, enabled by default) with file/folder pickers, drag-and-drop, and CLI parity in a single binary

## Usage

```text
j2n [OPTIONS] <jarFile> <outputDirectory>
j2n --gui [OPTIONS]
```

| Option | Description |
|:---|:---|
| `-w, --white-list <FILE>` | Only convert methods listed in `FILE` |
| `-b, --black-list <FILE>` | Never convert methods listed in `FILE` |
| `-a, --annotations` | Convert methods annotated `@Native` and, in `@Native` classes, methods not annotated `@NotNative` |
| `--custom-lib-dir <DIR>` | Directory inside the jar for the native library (default `native0`) |
| `--plain-lib-name <NAME>` | Use `System.loadLibrary(NAME)` and copy the library to the output directory instead of embedding/extracting it |
| `--keep-sources` | Keep generated Rust source and native library in `<outputDirectory>/j2n-gen` |
| `--debug` | Compatibility alias for `--keep-sources` |
| `--rustc <PATH>` | Rust compiler to use (default: `$J2N_RUSTC`, then `rustc`) |
| `-p, --platform <PLATFORM>` | Target platform: `hotspot` (default) or `std_java` (case-insensitive) |
| `-l, --libraries <DIR>` | Accepted for `native-obfuscator` compatibility; ignored (j2n converts only the input jar) |
| `--gui` | Launch the graphical interface |
| `-h, --help` | Show help |
| `-V, --version` | Show version |

Filter files contain one entry per line:

```text
com/example/MyClass
com/example/MyClass#method
com/example/MyClass#method!(I)V
com/example/*#get**
```

`*` matches within one package segment, `**` matches any characters. Blacklist entries take priority over whitelist entries. When `-a` is set, annotations are applied on top of the list filters: a method is converted if it is annotated `@Native`, or if its class is annotated `@Native` and the method is not annotated `@NotNative`. Methods that cannot be converted (for example `invokedynamic`, `jsr`/`ret`, or constructors with complex code before `super`/`this`) stay as normal Java bytecode so the output jar remains runnable.

## How It Works

1. Each class is parsed and eligible methods, including constructors, are translated to Rust code using raw JNI FFI.
2. Converted normal methods become direct `native` methods on their original class, exported under their JNI long symbol names, with no per-method bridge bytecode. Converted constructors keep only their `super`/`this` prologue and then call one private static native helper per converted constructor shape. Each converted class gets a `<clinit>` that calls `dev.j2n.Loader.ensure()` and, when needed, a static native helper for the original class initializer.
3. The generated Rust source and a small JNI runtime are compiled with `rustc --crate-type=cdylib`.
4. The native library and a minimal `dev.j2n.Loader` class are added to the output jar. The loader has no generated native method table and no properties file.
5. At runtime the loader extracts the library to a unique temporary file and calls `System.load` (or uses `System.loadLibrary` in plain mode). If a jar is loaded by multiple classloaders, each loader initialization extracts its own unique temporary file so every classloader gets its own native library instance.

### Requirements

- `j2n` itself is a single binary.
- At runtime, converting jars needs `rustc` and a working native linker for that toolchain.
- On Windows, if the selected `rustc` is the MSVC toolchain and `link.exe` is unavailable, install the Visual Studio C++ Build Tools or use a GNU Rust toolchain via `--rustc`, `J2N_RUSTC` (process or Windows user environment), or the GUI. For `windows-gnu` hosts, `j2n` automatically adds common MinGW `bin` directories (including Scoop and MSYS2) to `PATH` when `gcc` is not already available.
- Generated source is available with `--keep-sources` for debugging or manual compilation.

### Notes and Limitations

- Target architecture/OS is derived from `rustc -vV`; cross-compiling requires a configured Rust toolchain for that target.
- `META-INF/versions/` classes and signature files are not patched (`META-INF/*.SF`, `*.DSA`, `*.RSA`, `*.EC` are removed).
- Methods containing `invokedynamic` (for example Java 9+ string concatenation or lambdas) or `jsr`/`ret` are left as JVM bytecode.
- Interface default and static methods are left as JVM bytecode because the JVM does not permit `native` interface methods.
- Constructors are converted when their `super`/`this` call can be split from the rest of the body. Constructors that allocate objects, branch across, or store locals before that call fall back to bytecode.

## Built With

| Technology | Purpose |
|:---|:---|
| **Rust** | Core implementation and generated native library |
| **JNI** | Java Native Interface |
| **Java Bytecode** | Input format |
| **egui / eframe** | Optional GUI |
| **rfd** | Native file/folder dialogs for the GUI |

## Project Status

> [!WARNING]
> **Early Development**
>
> j2n is being actively built out. Features and functionality are subject to change.

## Development

Build with the default feature set (includes GUI):

```sh
cargo build --release
```

Build CLI only:

```sh
cargo build --release --no-default-features
```

## License

See the [LICENSE](https://github.com/slate213/j2n/blob/main/LICENSE) file.
