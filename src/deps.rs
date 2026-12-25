use crate::pipeline::{find_mingw_bin, resolve_rustc};
use std::env;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;

pub struct DependencyStatus {
    pub rustc: Option<PathBuf>,
    pub host: Option<String>,
    pub linker: Option<String>,
}

impl DependencyStatus {
    pub fn summary(&self) -> String {
        let rustc = match (&self.rustc, &self.host) {
            (Some(path), Some(host)) => format!("rustc: {} ({})", path.display(), host),
            _ => "rustc: not found".to_string(),
        };
        let linker = self
            .linker
            .clone()
            .unwrap_or_else(|| "native linker: not found".to_string());
        format!("{} | {}", rustc, linker)
    }
}

pub fn detected_linker_path(explicit_linker: Option<&Path>) -> Option<PathBuf> {
    if let Some(explicit) = explicit_linker {
        return resolve_linker(explicit);
    }
    let path = resolve_rustc(None);
    let host = rustc_host(&path)?;
    let lower = host.to_ascii_lowercase();
    if lower.contains("windows-msvc") {
        find_msvc_link()
            .and_then(|s| s.split_once(": ").map(|(_, p)| PathBuf::from(p.trim())))
    } else if lower.contains("windows-gnu") {
        find_min_mingw_gcc()
    } else if lower.contains("darwin") || lower.contains("apple") {
        let output = Command::new("xcode-select").arg("-p").output().ok()?;
        if output.status.success() {
            find_unix_compiler()
                .and_then(|s| s.split_once(": ").map(|(_, p)| PathBuf::from(p.trim())))
        } else {
            None
        }
    } else {
        find_unix_compiler()
            .and_then(|s| s.split_once(": ").map(|(_, p)| PathBuf::from(p.trim())))
    }
}

pub fn status(explicit_rustc: Option<&Path>, explicit_linker: Option<&Path>) -> DependencyStatus {
    let path = resolve_rustc(explicit_rustc.map(Path::to_path_buf));
    let host = rustc_host(&path);
    let linker = match explicit_linker {
        Some(explicit) => resolve_linker(explicit).map(|p| p.display().to_string()),
        None => host.as_deref().and_then(find_linker),
    };
    DependencyStatus {
        rustc: host.as_ref().map(|_| path),
        host,
        linker,
    }
}

fn resolve_linker(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    if path.components().count() == 1 {
        if let Some(name) = path.to_str() {
            return find_program(name);
        }
    }
    None
}

fn normalize_explicit(explicit_rustc: Option<&Path>) -> Option<&Path> {
    if let Some(path) = explicit_rustc {
        if !path.is_absolute() && path.components().count() == 1 && rustc_host(path).is_none() {
            return None;
        }
        return explicit_rustc;
    }
    None
}

pub fn install(
    explicit_rustc: Option<&Path>,
    explicit_linker: Option<&Path>,
    log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    log("Checking dependencies...");
    install_rustc(explicit_rustc, explicit_linker, log)?;
    install_linker(explicit_rustc, explicit_linker, log)?;
    install_gui_deps(log)?;
    log(&format!(
        "Dependencies are ready. {}",
        status(normalize_explicit(explicit_rustc), explicit_linker).summary()
    ));
    Ok(())
}

pub fn install_rustc(
    explicit_rustc: Option<&Path>,
    explicit_linker: Option<&Path>,
    log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let explicit_rustc = normalize_explicit(explicit_rustc);
    let current = status(explicit_rustc, explicit_linker);
    if let Some(path) = &current.rustc {
        log(&format!("rustc is already available: {}", path.display()));
        if let (Some(host), Some(rustup)) = (current.host.as_deref(), find_rustup()) {
            let _ = ensure_host_target(&rustup, host, log);
        }
        return Ok(());
    }
    log("rustc was not found. Installing the Rust toolchain with rustup...");
    install_rustup(log)?;
    let after = status(explicit_rustc, explicit_linker);
    if after.rustc.is_none() {
        return Err(
            "Rust was installed, but rustc is still not runnable. Restart j2n (or your terminal) and try again."
                .to_string(),
        );
    }
    if let (Some(host), Some(rustup)) = (after.host.as_deref(), find_rustup()) {
        let _ = ensure_host_target(&rustup, host, log);
    }
    log(&format!(
        "rustc is ready: {} ({})",
        after.rustc.unwrap().display(),
        after.host.unwrap_or_default()
    ));
    Ok(())
}

pub fn install_linker(
    explicit_rustc: Option<&Path>,
    explicit_linker: Option<&Path>,
    log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let explicit_rustc = normalize_explicit(explicit_rustc);
    if explicit_linker.is_some() {
        let current = status(explicit_rustc, explicit_linker);
        if let Some(linker) = &current.linker {
            log(&format!("Native linker is already available: {}", linker));
            return Ok(());
        }
        return Err(format!(
            "Native linker path not found or not executable: {}",
            explicit_linker.unwrap().display()
        ));
    }
    let current = status(explicit_rustc, None);
    let host = current.host.clone().ok_or_else(|| {
        "Install rustc first so j2n can determine which native linker to install.".to_string()
    })?;
    if let Some(linker) = &current.linker {
        log(&format!("Native linker is already available: {}", linker));
        return Ok(());
    }
    log(&format!(
        "No native linker found for {}. Installing the build tools needed by rustc...",
        host
    ));
    install_linker_for_host(&host, log)?;
    let after = status(explicit_rustc, None);
    if after.linker.is_none() {
        return Err(format!(
            "Linker installation finished, but j2n still cannot build native code: {}",
            after.summary()
        ));
    }
    log(&format!("Native linker is ready: {}", after.linker.unwrap()));
    Ok(())
}

fn rustc_host(path: &Path) -> Option<String> {
    let output = Command::new(path).arg("-vV").output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .map(|line| line.trim().to_string())
}

fn find_program_in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let candidate = dir.join(name);
    if candidate.is_file() {
        return Some(candidate);
    }
    if cfg!(windows) {
        for ext in ["exe", "cmd", "bat", "com"] {
            let candidate = dir.join(format!("{}.{}", name, ext));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_program(name: &str) -> Option<PathBuf> {
    if let Some(path) = env::var_os("PATH") {
        for dir in env::split_paths(&path) {
            if let Some(found) = find_program_in_dir(&dir, name) {
                return Some(found);
            }
        }
    }
    None
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
}

fn find_rustup() -> Option<PathBuf> {
    if let Some(home) = home_dir() {
        let dir = home.join(".cargo").join("bin");
        if let Some(found) = find_program_in_dir(&dir, "rustup") {
            return Some(found);
        }
    }
    find_program("rustup")
}

fn find_min_mingw_gcc() -> Option<PathBuf> {
    if let Some(mingw_bin) = find_mingw_bin() {
        for name in ["x86_64-w64-mingw32-gcc.exe", "aarch64-w64-mingw32-gcc.exe", "gcc.exe"] {
            let candidate = mingw_bin.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(path) = env::var_os("PATH") {
        for dir in env::split_paths(&path) {
            for name in ["x86_64-w64-mingw32-gcc.exe", "aarch64-w64-mingw32-gcc.exe", "gcc.exe"] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn find_msvc_link() -> Option<String> {
    let vswhere = Path::new(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    let output = Command::new(vswhere)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let root = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let msvc = root.join("VC").join("Tools").join("MSVC");
    let versions = std::fs::read_dir(&msvc).ok()?;
    for version in versions.flatten() {
        let bin = version.path().join("bin");
        let hosts = match std::fs::read_dir(&bin) {
            Ok(hosts) => hosts,
            Err(_) => continue,
        };
        for host in hosts.flatten() {
            for arch in ["x64", "x86", "arm64"] {
                let link = host.path().join(arch).join("link.exe");
                if link.is_file() {
                    return Some(format!("MSVC link.exe: {}", link.display()));
                }
            }
        }
    }
    None
}

fn find_unix_compiler() -> Option<String> {
    for name in ["cc", "gcc", "clang"] {
        if let Some(path) = find_program(name) {
            return Some(format!("{}: {}", name, path.display()));
        }
    }
    None
}

fn find_linker(host: &str) -> Option<String> {
    let lower = host.to_ascii_lowercase();
    if lower.contains("windows-msvc") {
        find_msvc_link()
    } else if lower.contains("windows-gnu") {
        find_min_mingw_gcc().map(|path| format!("MinGW gcc: {}", path.display()))
    } else if lower.contains("darwin") || lower.contains("apple") {
        let output = Command::new("xcode-select").arg("-p").output().ok()?;
        if output.status.success() {
            find_unix_compiler().or_else(|| Some("Xcode Command Line Tools".to_string()))
        } else {
            None
        }
    } else {
        find_unix_compiler()
    }
}

fn ensure_default_toolchain(rustup: &Path, log: &mut dyn FnMut(&str)) -> Result<(), String> {
    run_logged(
        Command::new(rustup).args(["toolchain", "install", "stable", "--profile", "minimal"]),
        log,
    )?;
    run_logged(Command::new(rustup).args(["default", "stable"]), log)?;
    Ok(())
}

fn ensure_host_target(rustup: &Path, host: &str, log: &mut dyn FnMut(&str)) -> Result<(), String> {
    log(&format!("Ensuring Rust target is installed: {}", host));
    run_logged(Command::new(rustup).args(["target", "add", host]), log)
}

fn install_rustup(log: &mut dyn FnMut(&str)) -> Result<(), String> {
    if let Some(rustup) = find_rustup() {
        log(&format!("Using existing rustup at {}", rustup.display()));
        return ensure_default_toolchain(&rustup, log);
    }
    if cfg!(windows) {
        if find_program("winget").is_some() {
            log("Installing rustup with winget package Rustlang.Rustup...");
            run_logged(
                Command::new("winget").args([
                    "install",
                    "--id",
                    "Rustlang.Rustup",
                    "-e",
                    "--accept-package-agreements",
                    "--accept-source-agreements",
                    "--silent",
                ]),
                log,
            )?;
        } else {
            download_windows_rustup(log)?;
        }
    } else {
        download_unix_rustup(log)?;
    }
    if let Some(rustup) = find_rustup() {
        return ensure_default_toolchain(&rustup, log);
    }
    Err("rustup was installed, but the rustup executable could not be found. Restart j2n and try again.".to_string())
}

fn download_windows_rustup(log: &mut dyn FnMut(&str)) -> Result<(), String> {
    let curl = find_program("curl").ok_or_else(|| {
        "Neither winget nor curl was found. Install Rust from https://rustup.rs and run j2n install-deps again."
            .to_string()
    })?;
    let init = env::temp_dir().join(format!("j2n-rustup-init-{}.exe", std::process::id()));
    log("Downloading rustup-init from https://win.rustup.rs/x86_64...");
    run_logged(
        Command::new(&curl).args([
            "-sSfL",
            "https://win.rustup.rs/x86_64",
            "-o",
            &init.to_string_lossy(),
        ]),
        log,
    )?;
    let result = run_logged(
        Command::new(&init).args(["-y", "--profile", "minimal"]),
        log,
    );
    let _ = std::fs::remove_file(&init);
    result
}

fn download_unix_rustup(log: &mut dyn FnMut(&str)) -> Result<(), String> {
    let script = env::temp_dir().join(format!("j2n-rustup-init-{}.sh", std::process::id()));
    if let Some(curl) = find_program("curl") {
        log("Downloading rustup installer from https://sh.rustup.rs...");
        run_logged(
            Command::new(curl).args([
                "-sSfL",
                "https://sh.rustup.rs",
                "-o",
                &script.to_string_lossy(),
            ]),
            log,
        )?;
    } else if let Some(wget) = find_program("wget") {
        log("Downloading rustup installer from https://sh.rustup.rs...");
        run_logged(
            Command::new(wget).args([
                "-qO",
                &script.to_string_lossy(),
                "https://sh.rustup.rs",
            ]),
            log,
        )?;
    } else {
        return Err(
            "Neither curl nor wget was found. Install Rust from https://rustup.rs and run j2n install-deps again."
                .to_string(),
        );
    }
    let result = run_logged(
        Command::new("sh")
            .arg(&script)
            .args(["-y", "--profile", "minimal"]),
        log,
    );
    let _ = std::fs::remove_file(&script);
    result
}

fn install_linker_for_host(host: &str, log: &mut dyn FnMut(&str)) -> Result<(), String> {
    let lower = host.to_ascii_lowercase();
    if lower.contains("windows-msvc") {
        if find_program("winget").is_some() {
            log("Installing Visual Studio C++ Build Tools with winget. This is a large download and may require administrator approval...");
            run_logged(
                Command::new("winget").args([
                    "install",
                    "--id",
                    "Microsoft.VisualStudio.2022.BuildTools",
                    "-e",
                    "--accept-package-agreements",
                    "--accept-source-agreements",
                    "--override",
                    "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended",
                ]),
                log,
            )?;
        } else {
            return Err(
                "The MSVC linker was not found. Install Visual Studio C++ Build Tools, or use a GNU Rust toolchain with MinGW."
                    .to_string(),
            );
        }
    } else if lower.contains("windows-gnu") {
        install_windows_mingw(log)?;
    } else if lower.contains("darwin") || lower.contains("apple") {
        log("Installing Xcode Command Line Tools...");
        let _ = Command::new("xcode-select").arg("--install").status();
        return Err(
            "Finish the Xcode Command Line Tools installation, then run j2n install-deps again."
                .to_string(),
        );
    } else {
        install_unix_compiler(log)?;
    }
    Ok(())
}

fn install_windows_mingw(log: &mut dyn FnMut(&str)) -> Result<(), String> {
    if find_min_mingw_gcc().is_some() {
        return Ok(());
    }
    if find_program("scoop").is_some() {
        log("Installing MinGW with scoop...");
        run_logged(
            Command::new("cmd").args(["/C", "scoop", "install", "mingw"]),
            log,
        )?;
    } else if find_program("winget").is_some() {
        log("Installing MSYS2 with winget to provide MinGW gcc...");
        run_logged(
            Command::new("winget").args([
                "install",
                "--id",
                "MSYS2.MSYS2",
                "-e",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--silent",
            ]),
            log,
        )?;
        let pacman = Path::new(r"C:\msys64\usr\bin\pacman.exe");
        if pacman.is_file() {
            log("Installing mingw-w64-x86_64-gcc with pacman...");
            run_logged(
                Command::new(pacman).args([
                    "-Sy",
                    "--noconfirm",
                    "--needed",
                    "mingw-w64-x86_64-gcc",
                ]),
                log,
            )?;
        }
    } else {
        return Err(
            "MinGW gcc was not found. Install MinGW-w64 (or scoop/winget) and run j2n install-deps again."
                .to_string(),
        );
    }
    if find_min_mingw_gcc().is_some() {
        Ok(())
    } else {
        Err("MinGW installation finished, but gcc could not be found.".to_string())
    }
}

fn install_unix_compiler(log: &mut dyn FnMut(&str)) -> Result<(), String> {
    if find_unix_compiler().is_some() {
        return Ok(());
    }
    let (program, args, label): (&str, Vec<&str>, &str) = if find_program("apt-get").is_some() {
        ("apt-get", vec!["install", "-y", "build-essential"], "build-essential")
    } else if find_program("dnf").is_some() {
        ("dnf", vec!["install", "-y", "gcc"], "gcc")
    } else if find_program("yum").is_some() {
        ("yum", vec!["install", "-y", "gcc"], "gcc")
    } else if find_program("pacman").is_some() {
        ("pacman", vec!["-Sy", "--noconfirm", "--needed", "gcc"], "gcc")
    } else if find_program("zypper").is_some() {
        ("zypper", vec!["--non-interactive", "install", "-y", "gcc"], "gcc")
    } else if find_program("apk").is_some() {
        ("apk", vec!["add", "--no-cache", "build-base"], "build-base")
    } else {
        return Err(
            "No C compiler was found. Install gcc or clang with your system package manager, then run j2n install-deps again."
                .to_string(),
        );
    };
    let is_root = env::var("USER").map_or(false, |u| u == "root")
        || env::var("EUID").map_or(false, |u| u == "0");
    let wrap = if is_root {
        None
    } else if find_program("pkexec").is_some()
        && (env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some())
    {
        Some("pkexec")
    } else if find_program("sudo").is_some() {
        Some("sudo")
    } else {
        return Err(format!(
            "Installing {} requires administrator privileges. Install it with your package manager and run j2n install-deps again.",
            label
        ));
    };
    log(&format!("Installing {} with {}...", label, program));
    let mut cmd = if let Some(wrap) = wrap {
        let mut cmd = Command::new(wrap);
        cmd.arg(program);
        cmd
    } else {
        Command::new(program)
    };
    cmd.args(&args);
    run_logged(&mut cmd, log)
}

fn command_label(cmd: &Command) -> String {
    let mut parts = vec![cmd.get_program().to_string_lossy().into_owned()];
    for arg in cmd.get_args() {
        parts.push(arg.to_string_lossy().into_owned());
    }
    parts.join(" ")
}

fn run_logged(cmd: &mut Command, log: &mut dyn FnMut(&str)) -> Result<(), String> {
    let label = command_label(cmd);
    log(&format!("Running: {}", label));
    let mut child = cmd
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to start '{}': {}", label, e))?;
    let (tx, rx) = mpsc::channel::<(bool, String)>();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let tx_out = tx.clone();
    let out_thread = stdout.map(|out| {
        thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                match line {
                    Ok(line) => {
                        if tx_out.send((false, line)).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        })
    });
    let err_thread = stderr.map(|err| {
        thread::spawn(move || {
            for line in BufReader::new(err).lines() {
                match line {
                    Ok(line) => {
                        if tx.send((true, line)).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        })
    });
    for (_is_err, line) in rx {
        log(&format!("  {}", line));
    }
    if let Some(thread) = out_thread {
        let _ = thread.join();
    }
    if let Some(thread) = err_thread {
        let _ = thread.join();
    }
    let status = child
        .wait()
        .map_err(|e| format!("failed to wait for '{}': {}", label, e))?;
    if !status.success() {
        return Err(format!("command failed ({}): {}", status, label));
    }
    Ok(())
}

fn install_gui_deps(log: &mut dyn FnMut(&str)) -> Result<(), String> {
    if !cfg!(target_os = "linux") {
        log("GUI runtime dependencies: no extra system packages required on this platform.");
        return Ok(());
    }
    let needed = [
        "libgtk-3-dev",
        "libxkbcommon-dev",
        "libwayland-dev",
        "libxcb-render0-dev",
        "libxcb-shape0-dev",
        "libxcb-xfixes0-dev",
    ];
    if find_program("apt-get").is_some() {
        log("Installing GUI build/runtime dependencies for Linux (GTK/Wayland/X11 dev packages)...");
        let (program, mut args, label): (&str, Vec<&str>, &str) = ("apt-get", vec!["install", "-y"], "Linux GUI dependencies");
        args.extend_from_slice(&needed);
        let is_root = env::var("USER").map_or(false, |u| u == "root") || env::var("EUID").map_or(false, |u| u == "0");
        let wrap = if is_root {
            None
        } else if find_program("pkexec").is_some() && (env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some()) {
            Some("pkexec")
        } else if find_program("sudo").is_some() {
            Some("sudo")
        } else {
            log("Skipping Linux GUI dependency install: no administrator privilege helper found.");
            return Ok(());
        };
        let mut cmd = if let Some(wrap) = wrap { let mut c = Command::new(wrap); c.arg(program); c } else { Command::new(program) };
        cmd.args(&args);
        let _ = label;
        return run_logged(&mut cmd, log);
    }
    log("Skipping Linux GUI dependency install: no supported package manager found (apt-get).");
    Ok(())
}
