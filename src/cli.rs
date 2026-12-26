use crate::pipeline::Options;
use std::path::PathBuf;

pub enum CliAction {
    Run(Options),
    InstallDeps {
        rustc: Option<PathBuf>,
        linker: Option<PathBuf>,
    },
    Gui(Option<Options>),
    Help,
    Version,
}

pub const HELP_TEXT: &str = "\
j2n - transpile .jar files into native JNI code and generate output .jar files

USAGE:
    j2n [OPTIONS] <jarFile> <outputDirectory>
    j2n install-deps
    j2n --gui [OPTIONS]

COMMANDS:
    install-deps                Check/install build dependencies: rustc toolchain,
                                native linker, and Linux GUI system packages
                                (accepts --rustc <PATH> and --linker <PATH>)

OPTIONS:
    -b, --black-list <PATTERNS> Never convert classes matching space-separated
                                patterns (e.g. com.example.* com.example.Main)
    -a, --annotations           With -a, convert methods annotated @Native and,
                                in @Native classes, methods not annotated
                                @NotNative
        --custom-lib-dir <DIR>  Directory inside the jar for the native library
                                (dots create nested folders, default: native0)
        --embedded-native-name <NAME>
                                File name for the embedded native library
                                (default: <arch>-<os>.<ext>, e.g. x64-windows.dll)
OBFUSCATION:
        --obfuscate-classes     Rename classes to random 2-letter names
        --obfuscate-methods     Rename methods to random 2-letter names
        --obfuscate-fields      Rename fields to random 2-letter names
        --strip-debug           Strip debug/source attributes (SourceFile,
                                LineNumberTable, LocalVariableTable, ...)
        --plain-lib-name <NAME> Use System.loadLibrary(NAME) instead of extracting
                                the native library; copies the library to the
                                output directory
        --keep-sources          Keep generated Rust sources and library in
                                <outputDirectory>/j2n-gen
        --debug-report          Write j2n-debug.txt with build info to output dir
        --debug                 Compatibility alias for --keep-sources
        --no-cache              Disable native library compilation cache (forces a fresh build)
        --rustc <PATH>          rustc executable to use (default: $J2N_RUSTC, saved settings, or rustc)
        --linker <PATH>         Native linker/compiler to use (gcc/clang/link.exe). Added to PATH for rustc.
    -p, --platform <PLATFORM>   Target platform: hotspot (default) or std_java
    -l, --libraries <DIR>       Accepted for native-obfuscator compatibility;
                                j2n converts the input jar and ignores DIR
        --gui                   Launch the graphical interface
        --install-deps          Same as the install-deps command
    -h, --help                  Show this help
    -V, --version               Show version

BLACKLIST PATTERNS (space-separated):
    com.example.* com.example.Main
    Patterns support * (within one package segment) and ** (any characters).
    Blacklist filters are applied before annotations when -a is set.
";

#[derive(Default)]
struct Parsed {
    blacklist: Option<String>,
    annotations: bool,
    custom_lib_dir: Option<String>,
    embedded_native_name: Option<String>,
    plain_lib_name: Option<String>,
    keep_sources: bool,
    debug_report: bool,
    rustc: Option<PathBuf>,
    linker: Option<PathBuf>,
    no_cache: bool,
    obfuscate_classes: bool,
    obfuscate_methods: bool,
    obfuscate_fields: bool,
    strip_debug: bool,
    gui: bool,
    install_deps: bool,
}

fn take_value(
    arg: &str,
    inline: Option<&str>,
    args: &[String],
    i: &mut usize,
) -> Result<String, String> {
    if let Some(v) = inline {
        return Ok(v.to_string());
    }
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("missing value for option {}", arg))
}

pub fn parse(args: &[String]) -> Result<CliAction, String> {
    let install_command = args.first().map(|s| s.as_str()) == Some("install-deps");
    let mut p = Parsed::default();
    let mut i = 0usize;
    let mut positional: Vec<String> = Vec::new();
    let mut no_more_options = false;

    if install_command {
        i = 1;
    }

    while i < args.len() {
        let arg = &args[i];
        if no_more_options {
            positional.push(arg.clone());
            i += 1;
            continue;
        }
        if arg == "--" {
            no_more_options = true;
            i += 1;
            continue;
        }
        if !arg.starts_with('-') || arg == "-" {
            positional.push(arg.clone());
            i += 1;
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (arg.as_str(), None),
        };
        match name {
            "-h" | "--help" => return Ok(CliAction::Help),
            "-V" | "--version" => return Ok(CliAction::Version),
            "--gui" => p.gui = true,
            "--install-deps" => p.install_deps = true,
            "-a" | "--annotations" => p.annotations = true,
            "--keep-sources" | "--debug" => p.keep_sources = true,
            "--debug-report" => p.debug_report = true,
            "-l" | "--libraries" => {
                let _ = take_value(name, inline, args, &mut i)?;
            }
            "-p" | "--platform" => {
                let v = take_value(name, inline, args, &mut i)?;
                match v.to_ascii_lowercase().as_str() {
                    "hotspot" | "std_java" => {}
                    "android" => {
                        return Err(
                            "platform 'android' is not supported by j2n (use hotspot or std_java)"
                                .to_string(),
                        )
                    }
                    _ => {
                        return Err(format!(
                            "unknown platform '{}' (expected hotspot or std_java)",
                            v
                        ))
                    }
                }
            }
            "-b" | "--black-list" => {
                let v = take_value(name, inline, args, &mut i)?;
                p.blacklist = Some(v);
            }
            "--custom-lib-dir" => {
                let v = take_value(name, inline, args, &mut i)?;
                p.custom_lib_dir = Some(v);
            }
            "--embedded-native-name" => {
                let v = take_value(name, inline, args, &mut i)?;
                p.embedded_native_name = Some(v);
            }
            "--plain-lib-name" => {
                let v = take_value(name, inline, args, &mut i)?;
                p.plain_lib_name = Some(v);
            }
            "--no-cache" => p.no_cache = true,
            "--obfuscate-classes" => p.obfuscate_classes = true,
            "--obfuscate-methods" => p.obfuscate_methods = true,
            "--obfuscate-fields" => p.obfuscate_fields = true,
            "--strip-debug" => p.strip_debug = true,
            "--rustc" => {
                let v = take_value(name, inline, args, &mut i)?;
                p.rustc = Some(PathBuf::from(v));
            }
            "--linker" => {
                let v = take_value(name, inline, args, &mut i)?;
                p.linker = Some(PathBuf::from(v));
            }
            other => return Err(format!("unknown option: {}", other)),
        }
        i += 1;
    }

    let build = |jar: PathBuf, output: PathBuf| Options {
        jar,
        output,
        blacklist: p.blacklist.clone(),
        annotations: p.annotations,
        custom_lib_dir: p.custom_lib_dir.clone(),
        embedded_native_name: p.embedded_native_name.clone(),
        plain_lib_name: p.plain_lib_name.clone(),
        keep_sources: p.keep_sources,
        rustc: p.rustc.clone(),
        linker: p.linker.clone(),
        no_cache: p.no_cache,
        debug_report: p.debug_report,
        obfuscate_classes: p.obfuscate_classes,
        obfuscate_methods: p.obfuscate_methods,
        obfuscate_fields: p.obfuscate_fields,
        strip_debug: p.strip_debug,
    };

    if p.install_deps || install_command {
        if !positional.is_empty() || p.gui {
            return Err("install-deps does not take positional arguments".to_string());
        }
        return Ok(CliAction::InstallDeps {
            rustc: p.rustc.clone(),
            linker: p.linker.clone(),
        });
    }

    if p.gui {
        if positional.is_empty() {
            return Ok(CliAction::Gui(None));
        }
        if positional.len() != 2 {
            return Err(
                "--gui expects either no positional arguments or <jarFile> <outputDirectory>"
                    .to_string(),
            );
        }
        let jar = PathBuf::from(&positional[0]);
        let output = PathBuf::from(&positional[1]);
        return Ok(CliAction::Gui(Some(build(jar, output))));
    }

    if positional.len() != 2 {
        return Err(
            "expected <jarFile> and <outputDirectory> (use --help for usage)".to_string(),
        );
    }
    let jar = PathBuf::from(&positional[0]);
    let output = PathBuf::from(&positional[1]);
    Ok(CliAction::Run(build(jar, output)))
}
