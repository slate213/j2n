<h1 align="center">j2n</h1>
<p align="center">
  Java Bytecode to Native JNI Compiler — Written in Rust 
</p>
<p align="center">
  Only Supports Windows for now.
</p>

j2n transforms compiled Java `.jar` archives into native JNI code and shared libraries. Java methods are translated to Rust, compiled with `rustc` into a platform shared library, embedded in the jar, and loaded automatically at runtime.

This project was developed with reference to and inspired by [native-obfuscator](https://github.com/radioegor146/native-obfuscator). Full credit goes to its original author for the ideas and inspiration.

## Features

- [x] `.jar` archive support
- [x] Java bytecode parsing (class file versions 45–200, including Java 8–25)
- [x] JNI code generation
- [x] Native shared library generation
- [x] Java method transformation
- [x] Cross-platform compilation (target follows the selected `rustc` host triple)
- [x] Blacklist and annotation-based method filtering
- [x] Modular jar support (`module-info.class` includes the minimal loader package)
- [x] GUI (`--gui`, always included) with file/folder pickers, drag-and-drop, dependency installation, and CLI parity in a single binary
- [x] Automatic `dev.j2n.Loader` class generation (no external loader assets)
- [x] Dependency check and installer (`j2n install-deps` or the GUI button)
- [x] Native library compilation cache for fast repeated conversions
- [x] Non-recoverable two-letter obfuscation for classes, methods, and fields, plus debug-info stripping

## Usage

```text
j2n [OPTIONS] <jarFile> <outputDirectory>
j2n install-deps
j2n --gui [OPTIONS]
```

| Option | Description |
|:---|:---|
| `-b, --black-list <PATTERNS>` | Never convert classes matching space-separated patterns (e.g. `com.example.* com.example.Main`) |
| `-a, --annotations` | Convert methods annotated `@Native` and, in `@Native` classes, methods not annotated `@NotNative` |
| `--custom-lib-dir <DIR>` | Directory inside the jar for the native library (dots create nested folders, default `native0`) |
| `--embedded-native-name <NAME>` | File name for the embedded native library (default `<arch>-<os>.<ext>`, e.g. `x64-windows.dll`) |
| `--obfuscate-classes` | Rename classes to random 2-letter names and delete all references |
| `--obfuscate-methods` | Rename methods to random 2-letter names and delete all references |
| `--obfuscate-fields` | Rename fields to random 2-letter names and delete all references |
| `--strip-debug` | Strip `SourceFile`, `SourceDebugExtension`, `LineNumberTable`, `LocalVariableTable`, `LocalVariableTypeTable`, and other debug attributes |
| `--plain-lib-name <NAME>` | Use `System.loadLibrary(NAME)` and copy the library to the output directory instead of embedding/extracting it |
| `--keep-sources` | Keep generated Rust source and native library in `<outputDirectory>/j2n-gen` |
| `--debug-report` | Write `j2n-debug.txt` (options, target, timing, counts) to the output directory |
| `--debug` | Compatibility alias for `--keep-sources` |
| `--no-cache` | Disable the native library compilation cache (force a fresh `rustc` build) |
| `--rustc <PATH>` | Rust compiler to use (default: `$J2N_RUSTC`, saved settings, then `rustc`) |
| `--linker <PATH>` | Native linker/compiler to use (added to `PATH`, and passed to `-C linker=` for gcc/clang). Also accepted by `install-deps` |
| `-p, --platform <PLATFORM>` | Target platform: `hotspot` (default) or `std_java` (case-insensitive) |
| `-l, --libraries <DIR>` | Accepted for `native-obfuscator` compatibility; ignored (j2n converts only the input jar) |
| `--gui` | Launch the graphical interface |
| `--install-deps` | Check/install Rust, native linker, and Linux GUI system packages (same as `j2n install-deps`) |
| `-h, --help` | Show help |
| `-V, --version` | Show version |

The blacklist is a space-separated list of class patterns, for example `com.example.* com.example.Main`. Dots are treated as package separators, so `com.example.*` matches `com/example/MyClass` and `com.example.main` matches `com/example/main`. `*` matches within one package segment, `**` matches any characters. When `-a` is set, annotations are applied on top of the blacklist: a method is converted if it is annotated `@Native`, or if its class is annotated `@Native` and the method is not annotated `@NotNative`. Methods that cannot be converted (for example `invokedynamic`, `jsr`/`ret`, or constructors with complex code before `super`/`this`) stay as normal Java bytecode so the output jar remains runnable.

Obfuscation runs after blacklist matching and before JNI translation, so generated native symbols, field/method lookups, class paths, and the loader's main-class call all use the obfuscated names. Names are random two-letter identifiers chosen per run; no seed or mapping is written. Known JVM overrides (`<init>`, `<clinit>`, `main`, `toString`, `hashCode`, `equals`, etc.), classes/members referenced from outside the jar, and the generated `dev.j2n.Loader` are kept intact.

## How It Works

1. Each class is parsed and eligible methods, including constructors, are translated to Rust code using raw JNI FFI.
2. Converted normal methods become direct `native` methods on their original class, exported under their JNI long symbol names, with no per-method bridge bytecode. Converted constructors keep only their `super`/`this` prologue and then call one private static native helper per converted constructor shape. Eligible instance and static fields are moved into native storage. Each converted class gets a `<clinit>` that calls `dev.j2n.Loader.ensure()` and, when needed, a static native helper for the original class initializer; static initialization is guarded in Rust with parent-chain ordering and reentrancy protection.
3. The generated Rust source and a small JNI runtime are compiled with `rustc --crate-type=cdylib -C opt-level=0 -C codegen-units=16 -C panic=abort -C debuginfo=0 -C strip=debuginfo` (plus `-C link-arg=-Wl,--strip-all` on GNU/Unix hosts) for fast cold builds without sacrificing native loop performance; methods with no exception handlers return directly on JNI exceptions instead of dispatching through an exception state.
4. The native library and a minimal `dev.j2n.Loader` class generated at runtime are added to the output jar. The loader has no generated native method table and no properties file. Compiled native libraries use a persistent cache (`J2N_CACHE_DIR`, or `%LOCALAPPDATA%\j2n\cache` on Windows / `~/.cache/j2n` elsewhere) keyed by the generated source, embedded runtime, full `rustc -vV` output, target ABI, compiler/linker versions, and optimization flags, so repeated conversions of the same jar skip `rustc`. `--debug-report` writes per-phase timings to `j2n-debug.txt`, and classes are converted in parallel for larger jars while preserving deterministic output.
5. At runtime the loader extracts the library to a unique temporary file and calls `System.load` (or uses `System.loadLibrary` in plain mode). Every converted class calls `dev.j2n.Loader.ensure()` from its own `<clinit>`, so jars loaded through isolated `URLClassLoader`s (including `JarRsrcLoader` with a `null` or platform parent) register the native library in that loader. Each loader initialization extracts its own unique temporary file so every classloader gets its own native library instance.

### Requirements

- `j2n` itself is a single binary with the GUI always compiled in.
- At runtime, converting jars needs `rustc` and a working native linker for that toolchain. Run `j2n install-deps` (or click **Install dependencies** in the GUI) to check for missing dependencies and install Rust via `rustup`, add the matching Rust target, install a native linker (MinGW, MSVC Build Tools, or a system C compiler), and install Linux GUI system packages where needed. In the GUI's **Dependencies** section (or with `--rustc` / `--linker`), you can type command names (for example `rustc` or `gcc`) or browse to the paths of existing `rustc` and linker executables instead of installing them. Resolved dependency locations are auto-saved to `%APPDATA%\J2N\settings.txt` on Windows (`$XDG_CONFIG_HOME/J2N/settings.txt` or `$HOME/.config/J2N/settings.txt` elsewhere) and reused automatically on later runs.
- On Windows, if the selected `rustc` is the MSVC toolchain and `link.exe` is unavailable, install the Visual Studio C++ Build Tools or use a GNU Rust toolchain via `--rustc`, `J2N_RUSTC` (process or Windows user environment), or the GUI. For `windows-gnu` hosts, `j2n` automatically adds common MinGW `bin` directories (including Scoop and MSYS2) to `PATH` when `gcc` is not already available.
- Generated source is available with `--keep-sources` for debugging or manual compilation.

### Notes and Limitations

- Target architecture/OS is derived from `rustc -vV`; cross-compiling requires a configured Rust toolchain for that target.
- `META-INF/versions/` classes and signature files are not patched (`META-INF/*.SF`, `*.DSA`, `*.RSA`, `*.EC` are removed).
- Methods containing `invokedynamic` (for example Java 9+ string concatenation or lambdas) or `jsr`/`ret` are left as JVM bytecode.
- Interface default and static methods are left as JVM bytecode because the JVM does not permit `native` interface methods.
- Constructors are converted when their `super`/`this` call can be split from the rest of the body. Constructors that allocate objects, branch across, or store locals before that call fall back to bytecode. The JVM forbids native `<init>` and `<clinit>`, so native bodies run through private static helpers.
- Fields are moved to native storage only when they are not referenced by retained bytecode or by unconverted classes. Reflection, serialization, and external Java bytecode accessing a moved field directly are not supported.
- On Java 24+ pass `--enable-native-access=ALL-UNNAMED` to silence the `System::load` warning.

## Built With

| Technology | Purpose |
|:---|:---|
| **Rust** | Core implementation and generated native library |
| **JNI** | Java Native Interface |
| **Java Bytecode** | Input format |
| **egui / eframe** | GUI |
| **rfd** | Native file/folder dialogs for the GUI |

## Project Status

> [!WARNING]
> **Early Development**
>
> j2n is being actively built out. Features and functionality are subject to change.

## Development

Build (the GUI is always included):

```sh
cargo build --release
```

## License

See the [LICENSE](https://github.com/slate213/j2n/blob/main/LICENSE) file.
