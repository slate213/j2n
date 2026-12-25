use std::fs;
use std::path::{Path, PathBuf};

fn settings_path() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(PathBuf::from(appdata).join("J2N").join("settings.txt"));
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(xdg).join("J2N").join("settings.txt"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        return Some(PathBuf::from(home).join(".config").join("J2N").join("settings.txt"));
    }
    None
}

fn resolve_cmd(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(name);
    if p.is_file() { return Some(p); }
    if p.components().count() != 1 { return None; }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(name);
        if cand.is_file() { return Some(cand); }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat", "com"] {
                let cand = dir.join(format!("{}.{}", name, ext));
                if cand.is_file() { return Some(cand); }
            }
        }
    }
    None
}

pub fn normalize_dep(value: Option<&Path>) -> Option<PathBuf> {
    let p = value?;
    let s = p.to_string_lossy();
    let t = s.trim();
    if t.is_empty() { return None; }
    let p = PathBuf::from(t);
    if p.is_file() { return Some(p); }
    if p.components().count() == 1 {
        if let Some(found) = resolve_cmd(t) { return Some(found); }
        return Some(p); // save bare cmd name; may resolve later via PATH
    }
    Some(p)
}

pub fn load() -> (Option<PathBuf>, Option<PathBuf>) {
    let Some(path) = settings_path() else { return (None, None); };
    let Ok(text) = fs::read_to_string(path) else { return (None, None); };
    let mut rustc = None;
    let mut linker = None;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("rustc=") {
            let v = v.trim();
            if !v.is_empty() { rustc = normalize_dep(Some(Path::new(v))); }
        } else if let Some(v) = line.strip_prefix("linker=") {
            let v = v.trim();
            if !v.is_empty() { linker = normalize_dep(Some(Path::new(v))); }
        }
    }
    (rustc, linker)
}

pub fn save(rustc: Option<&Path>, linker: Option<&Path>) {
    let Some(path) = settings_path() else { return; };
    let rustc = normalize_dep(rustc);
    let linker = normalize_dep(linker);
    if rustc.is_none() && linker.is_none() { return; }
    if let Some(parent) = path.parent() { let _ = fs::create_dir_all(parent); }
    let mut out = String::new();
    if let Some(p) = rustc { out.push_str("rustc="); out.push_str(&p.to_string_lossy()); out.push('\n'); }
    if let Some(p) = linker { out.push_str("linker="); out.push_str(&p.to_string_lossy()); out.push('\n'); }
    let _ = fs::write(path, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_dep_accepts_command_name() {
        let p = Path::new("rustc");
        let resolved = normalize_dep(Some(p)).expect("bare command name should be accepted");
        assert!(!resolved.as_os_str().is_empty());
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("j2n-settings-test-{}", std::process::id()));
        std::env::set_var("APPDATA", &dir);
        save(Some(Path::new("rustc")), Some(Path::new("x86_64-w64-mingw32-gcc.exe")));
        let (rustc, linker) = load();
        assert!(rustc.is_some());
        assert!(linker.is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
