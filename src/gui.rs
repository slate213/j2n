use crate::deps;
use crate::pipeline::{self, Options, RunResult};
use eframe::egui;
use rfd::FileDialog;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

fn cmd_out(line: &str) {
    println!("[j2n] {}", line);
    let _ = io::stdout().flush();
}

fn cmd_err(line: &str) {
    eprintln!("[j2n] {}", line);
    let _ = io::stderr().flush();
}

enum Msg {
    Log(String),
    Done(Result<RunResult, String>),
    DepsDone(InstallTarget, Result<(), String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InstallTarget {
    Rustc,
    Linker,
}

impl InstallTarget {
    fn label(self) -> &'static str {
        match self {
            InstallTarget::Rustc => "Rust toolchain",
            InstallTarget::Linker => "Native linker",
        }
    }
}

#[derive(Clone, Copy)]
enum PickKind {
    None,
    Jar,
    File,
    Folder,
}

fn pick_path(kind: PickKind) -> Option<PathBuf> {
    match kind {
        PickKind::None => None,
        PickKind::Jar => FileDialog::new()
            .set_title("Select input jar")
            .add_filter("Java archives", &["jar", "zip"])
            .pick_file(),
        PickKind::File => FileDialog::new().pick_file(),
        PickKind::Folder => FileDialog::new()
            .set_title("Select output directory")
            .pick_folder(),
    }
}

fn path_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    enabled: bool,
    pick: PickKind,
    tooltip: &str,
) -> Option<PathBuf> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.add_sized([128.0, 20.0], egui::Label::new(label));
        let button_width = if matches!(pick, PickKind::None) {
            0.0
        } else {
            84.0
        };
        let spacing = if button_width > 0.0 { 8.0 } else { 0.0 };
        let edit_width = (ui.available_width() - button_width - spacing).max(100.0);
        let response = ui.add_enabled(
            enabled,
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .desired_width(edit_width),
        );
        if !tooltip.is_empty() {
            response.on_hover_text(tooltip);
        }
        if !matches!(pick, PickKind::None) {
            let button = ui
                .add_enabled(enabled, egui::Button::new("Browse..."))
                .on_hover_text(tooltip);
            if button.clicked() {
                if let Some(path) = pick_path(pick) {
                    *value = path.to_string_lossy().into_owned();
                    picked = Some(path);
                }
            }
        }
    });
    picked
}

fn dep_row(
    ui: &mut egui::Ui,
    label: &str,
    status: &str,
    path_value: &mut String,
    hint: &str,
    ready: bool,
    button_enabled: bool,
    installing: bool,
    tooltip: &str,
) -> (bool, bool) {
    let mut clicked = false;
    let mut changed = false;
    let color = if ready {
        egui::Color32::from_rgb(60, 170, 80)
    } else {
        egui::Color32::from_rgb(200, 145, 55)
    };
    ui.horizontal(|ui| {
        ui.add_sized([128.0, 20.0], egui::Label::new(label));
        let install_width = 84.0;
        let browse_width = 84.0;
        let spacing = 16.0;
        let edit_width = (ui.available_width() - install_width - browse_width - spacing).max(100.0);
        let resp = ui
            .add(
                egui::TextEdit::singleline(path_value)
                    .hint_text(hint)
                    .desired_width(edit_width)
                    .text_color(color),
            )
            .on_hover_text(format!("{}\n{}", status, tooltip));
        if resp.changed() { changed = true; }
        if ui.button("Browse...").on_hover_text(tooltip).clicked() {
            if let Some(path) = pick_path(PickKind::File) {
                *path_value = path.to_string_lossy().into_owned();
                changed = true;
            }
        }
        let button_text = if installing { "Installing" } else { "Install" };
        let button = egui::Button::new(button_text).min_size(egui::vec2(84.0, 20.0));
        if ui
            .add_enabled(button_enabled && !installing, button)
            .on_hover_text(tooltip)
            .clicked()
        {
            clicked = true;
        }
    });
    (clicked, changed)
}

pub struct App {
    jar: String,
    output: String,
    blacklist: String,
    annotations: bool,
    custom_lib_dir: String,
    embedded_native_name: String,
    plain_lib_name: String,
    keep_sources: bool,
    debug_report: bool,
    obfuscate_classes: bool,
    obfuscate_methods: bool,
    obfuscate_fields: bool,
    strip_debug: bool,
    rustc: String,
    linker: String,
    logs: Vec<String>,
    result: Option<Result<RunResult, String>>,
    running: bool,
    deps_status: Option<deps::DependencyStatus>,
    deps_message: Option<(bool, String)>,
    deps_running: Option<InstallTarget>,
    rx: Option<Receiver<Msg>>,
}

impl App {
    fn from_prefill(prefill: Option<Options>) -> Self {
        let mut app = App {
            jar: String::new(),
            output: String::new(),
            blacklist: String::new(),
            annotations: false,
            custom_lib_dir: String::new(),
            embedded_native_name: String::new(),
            plain_lib_name: String::new(),
            keep_sources: false,
            debug_report: false,
            obfuscate_classes: false,
            obfuscate_methods: false,
            obfuscate_fields: false,
            strip_debug: false,
            rustc: String::new(),
            linker: String::new(),
            logs: Vec::new(),
            result: None,
            running: false,
            deps_status: None,
            deps_message: None,
            deps_running: None,
            rx: None,
        };
        let (saved_rustc, saved_linker) = crate::settings::load();
        if let Some(o) = prefill {
            app.jar = o.jar.to_string_lossy().into_owned();
            app.output = o.output.to_string_lossy().into_owned();
            app.blacklist = o.blacklist.unwrap_or_default();
            app.annotations = o.annotations;
            app.custom_lib_dir = o.custom_lib_dir.unwrap_or_default();
            app.embedded_native_name = o.embedded_native_name.unwrap_or_default();
            app.plain_lib_name = o.plain_lib_name.unwrap_or_default();
            app.keep_sources = o.keep_sources;
            app.debug_report = o.debug_report;
            app.obfuscate_classes = o.obfuscate_classes;
            app.obfuscate_methods = o.obfuscate_methods;
            app.obfuscate_fields = o.obfuscate_fields;
            app.strip_debug = o.strip_debug;
            if let Some(p) = o.rustc {
                app.rustc = p.to_string_lossy().into_owned();
            }
            if let Some(p) = o.linker {
                app.linker = p.to_string_lossy().into_owned();
            }
        }
        if app.rustc.trim().is_empty() {
            if let Some(p) = saved_rustc { app.rustc = p.to_string_lossy().into_owned(); }
        }
        if app.linker.trim().is_empty() {
            if let Some(p) = saved_linker { app.linker = p.to_string_lossy().into_owned(); }
        }
        app.refresh_deps_status();
        app
    }

    fn refresh_deps_status(&mut self) {
        let explicit = Self::opt_path(&self.rustc);
        let explicit_linker = Self::opt_path(&self.linker);
        self.deps_status = Some(deps::status(
            explicit.as_deref(),
            explicit_linker.as_deref(),
        ));
        let detected_linker = deps::detected_linker_path(explicit_linker.as_deref());
        let rustc = explicit
            .as_deref()
            .or_else(|| self.deps_status.as_ref().and_then(|s| s.rustc.as_deref()));
        crate::settings::save(
            rustc,
            explicit_linker.as_deref().or(detected_linker.as_deref()),
        );
    }

    fn opt_path(s: &str) -> Option<PathBuf> {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(PathBuf::from(t))
        }
    }

    fn opt_string(s: &str) -> Option<String> {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    }

    fn suggest_output_from_jar(&mut self, jar: &Path) {
        if !self.output.trim().is_empty() {
            return;
        }
        let Some(stem) = jar.file_stem() else {
            return;
        };
        let mut name = stem.to_os_string();
        name.push("-out");
        let candidate = match jar.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
            _ => PathBuf::from(name),
        };
        self.output = candidate.to_string_lossy().into_owned();
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        if self.running || self.deps_running.is_some() {
            return;
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for path in dropped {
            if path.is_dir() {
                self.output = path.to_string_lossy().into_owned();
            } else {
                let is_jar = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("jar"))
                    .unwrap_or(false);
                if is_jar || self.jar.trim().is_empty() {
                    self.jar = path.to_string_lossy().into_owned();
                    self.suggest_output_from_jar(&path);
                }
            }
        }
    }

    fn start(&mut self) {
        if self.running || self.deps_running.is_some() {
            return;
        }
        let jar = match Self::opt_path(&self.jar) {
            Some(jar) => jar,
            None => {
                let msg = "please choose an input jar file";
                cmd_err(msg);
                self.result = Some(Err(msg.into()));
                return;
            }
        };
        let output = match Self::opt_path(&self.output) {
            Some(output) => output,
            None => {
                let msg = "please choose an output directory";
                cmd_err(msg);
                self.result = Some(Err(msg.into()));
                return;
            }
        };
        let opts = Options {
            jar,
            output,
            blacklist: Self::opt_string(&self.blacklist),
            annotations: self.annotations,
            custom_lib_dir: Self::opt_string(&self.custom_lib_dir),
            embedded_native_name: Self::opt_string(&self.embedded_native_name),
            plain_lib_name: Self::opt_string(&self.plain_lib_name),
            keep_sources: self.keep_sources,
            rustc: Self::opt_path(&self.rustc),
            linker: Self::opt_path(&self.linker),
            no_cache: false,
            debug_report: self.debug_report,
            obfuscate_classes: self.obfuscate_classes,
            obfuscate_methods: self.obfuscate_methods,
            obfuscate_fields: self.obfuscate_fields,
            strip_debug: self.strip_debug,
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.logs.clear();
        self.result = None;
        self.deps_message = None;
        self.running = true;
        cmd_out(&format!(
            "starting conversion: {} -> {}",
            opts.jar.display(),
            opts.output.display()
        ));
        thread::spawn(move || {
            let mut log = |line: &str| {
                cmd_out(line);
                let _ = tx.send(Msg::Log(line.to_string()));
            };
            let res = pipeline::run(&opts, &mut log);
            match &res {
                Ok(r) => cmd_out(&format!(
                    "done: converted {} methods in {} classes ({} kept as bytecode). Output: {}",
                    r.converted_methods,
                    r.converted_classes,
                    r.skipped_methods,
                    r.output_jar.display()
                )),
                Err(e) => cmd_err(&format!("error: {}", e)),
            }
            let _ = tx.send(Msg::Done(res));
        });
    }

    fn start_install_deps(&mut self, target: InstallTarget) {
        if self.running || self.deps_running.is_some() {
            return;
        }
        let explicit = Self::opt_path(&self.rustc);
        let explicit_linker = Self::opt_path(&self.linker);
        self.refresh_deps_status();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.logs.clear();
        self.result = None;
        self.deps_message = None;
        self.deps_running = Some(target);
        cmd_out(&format!("installing {}...", target.label().to_ascii_lowercase()));
        thread::spawn(move || {
            let mut log = |line: &str| {
                cmd_out(line);
                let _ = tx.send(Msg::Log(line.to_string()));
            };
            let res = match target {
                InstallTarget::Rustc => {
                    deps::install_rustc(explicit.as_deref(), explicit_linker.as_deref(), &mut log)
                }
                InstallTarget::Linker => {
                    deps::install_linker(explicit.as_deref(), explicit_linker.as_deref(), &mut log)
                }
            };
            if let Err(e) = &res {
                cmd_err(&format!("error: {}", e));
            }
            let _ = tx.send(Msg::DepsDone(target, res));
        });
    }

    fn poll(&mut self) -> bool {
        let mut got = false;
        loop {
            let msg = match self.rx.as_ref().and_then(|r| r.try_recv().ok()) {
                Some(m) => m,
                None => break,
            };
            got = true;
            match msg {
                Msg::Log(l) => self.logs.push(l),
                Msg::Done(r) => {
                    self.result = Some(r);
                    self.running = false;
                    self.rx = None;
                }
                Msg::DepsDone(target, r) => {
                    let bare_rustc = Self::opt_path(&self.rustc).map_or(false, |p| {
                        !p.is_absolute() && p.components().count() == 1
                    });
                    if matches!(r, Ok(())) && bare_rustc {
                        if let Some(path) = deps::status(None, None).rustc {
                            if path.is_absolute() {
                                self.rustc = path.to_string_lossy().into_owned();
                            }
                        }
                    }
                    self.deps_message = Some(match &r {
                        Ok(()) => (true, format!("{} is ready.", target.label())),
                        Err(e) => (false, format!("{}: {}", target.label(), e)),
                    });
                    self.deps_running = None;
                    self.rx = None;
                    self.refresh_deps_status();
                }
            }
        }
        got
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.poll() {
            ctx.request_repaint();
        }
        if self.running || self.deps_running.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.handle_dropped_files(&ctx);

        egui::CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("j2n");
                ui.label(egui::RichText::new("Java bytecode to native JNI").weak());
            });
            ui.add_space(4.0);
            ui.separator();

            let enabled = !self.running && self.deps_running.is_none();

            ui.add_space(2.0);
            ui.strong("Paths");
            if let Some(path) = path_row(
                ui,
                "Input jar",
                &mut self.jar,
                "path/to/input.jar",
                enabled,
                PickKind::Jar,
                "Jar file to convert",
            ) {
                self.suggest_output_from_jar(&path);
            }
            path_row(
                ui,
                "Output directory",
                &mut self.output,
                "path/to/output",
                enabled,
                PickKind::Folder,
                "Directory for the converted jar and native library",
            );
            path_row(
                ui,
                "Blacklist",
                &mut self.blacklist,
                "com.example.* com.example.Main",
                enabled,
                PickKind::None,
                "Space-separated class patterns to skip (e.g. com.example.* or com.example.Main); * stays within one package segment, ** matches anything",
            );

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);
            ui.strong("Options");
            ui.horizontal(|ui| {
                ui.add_enabled(enabled, egui::Checkbox::new(&mut self.annotations, "Annotations"))
                    .on_hover_text(
                        "Convert methods annotated @Native and, in @Native classes, methods not annotated @NotNative",
                    );
                ui.add_enabled(enabled, egui::Checkbox::new(&mut self.keep_sources, "Keep sources"))
                    .on_hover_text("Keep generated Rust sources and native library in <output>/j2n-gen");
                ui.add_enabled(enabled, egui::Checkbox::new(&mut self.debug_report, "Debug report"))
                    .on_hover_text("Write j2n-debug.txt with options, timing, and conversion summary to the output directory");
            });
            path_row(
                ui,
                "Custom lib dir",
                &mut self.custom_lib_dir,
                "native0",
                enabled,
                PickKind::None,
                "Directory inside the jar for the native library (dots create nested folders, e.g. main.lib -> main/lib)",
            );
            path_row(
                ui,
                "Embedded Native name",
                &mut self.embedded_native_name,
                "x64-windows.dll",
                enabled,
                PickKind::None,
                "Optional file name for the embedded native library inside the jar (default: <arch>-<os>.<ext>)",
            );
            path_row(
                ui,
                "Plain lib name",
                &mut self.plain_lib_name,
                "(optional)",
                enabled,
                PickKind::None,
                "Use System.loadLibrary(NAME) and copy the native library to the output directory",
            );
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);
            ui.strong("Obfuscation");
            ui.horizontal(|ui| {
                ui.label("Class Obfuscation");
                ui.add_enabled(enabled, egui::Checkbox::new(&mut self.obfuscate_fields, "Field"))
                    .on_hover_text("Rename fields to random 2-letter names and delete all references");
                ui.add_enabled(enabled, egui::Checkbox::new(&mut self.obfuscate_methods, "Method"))
                    .on_hover_text("Rename methods to random 2-letter names and delete all references");
                ui.add_enabled(enabled, egui::Checkbox::new(&mut self.obfuscate_classes, "Class"))
                    .on_hover_text("Rename classes to random 2-letter names and delete all references");
                ui.add_enabled(enabled, egui::Checkbox::new(&mut self.strip_debug, "Strip debug info"))
                    .on_hover_text("Remove SourceFile, LineNumberTable, LocalVariableTable, and other debug attributes");
            });
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);
            ui.strong("Dependencies");
            let (rustc_status, rustc_ready, linker_status, linker_ready) = match &self.deps_status {
                Some(status) => {
                    let rustc_status = match (&status.rustc, &status.host) {
                        (Some(path), Some(host)) => format!("{} ({})", path.display(), host),
                        (Some(path), None) => path.display().to_string(),
                        _ => "rustc not found".to_string(),
                    };
                    let linker_status = status.linker.clone().unwrap_or_else(|| {
                        if status.rustc.is_some() {
                            "native linker not found".to_string()
                        } else {
                            "install rustc first".to_string()
                        }
                    });
                    (
                        rustc_status,
                        status.rustc.is_some(),
                        linker_status,
                        status.linker.is_some(),
                    )
                }
                None => (
                    "Checking...".to_string(),
                    false,
                    "Checking...".to_string(),
                    false,
                ),
            };
            let (install_rustc, rustc_changed) = dep_row(
                ui,
                "Rustc",
                &rustc_status,
                &mut self.rustc,
                "path/to/rustc.exe (or rustc)",
                rustc_ready,
                enabled && !rustc_ready,
                self.deps_running == Some(InstallTarget::Rustc),
                if rustc_ready { "Rust toolchain detected (path can be overridden)" } else { "Install rustc with rustup, or enter an existing rustc path" },
            );
            if rustc_changed { self.refresh_deps_status(); }
            if install_rustc { self.start_install_deps(InstallTarget::Rustc); }

            let (install_linker, linker_changed) = dep_row(
                ui,
                "Native linker",
                &linker_status,
                &mut self.linker,
                "path/to/gcc.exe / clang / link.exe",
                linker_ready,
                enabled && !linker_ready,
                self.deps_running == Some(InstallTarget::Linker),
                if linker_ready { "Native linker detected (path can be overridden)" } else { "Install or enter the linker/compiler used by rustc" },
            );
            if linker_changed { self.refresh_deps_status(); }
            if install_linker { self.start_install_deps(InstallTarget::Linker); }
            if let Some((ok, message)) = &self.deps_message {
                if *ok {
                    ui.colored_label(egui::Color32::from_rgb(60, 170, 80), message);
                } else {
                    ui.colored_label(egui::Color32::from_rgb(220, 70, 70), message);
                }
            }

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let convert = egui::Button::new(egui::RichText::new("Convert").strong())
                    .min_size(egui::vec2(96.0, 30.0));
                if ui.add_enabled(enabled, convert).clicked() {
                    self.start();
                }
                if self.running {
                    ui.spinner();
                    let task = self.logs.last().map(String::as_str).unwrap_or("Running...");
                    ui.label(task);
                }
            });

            if let Some(res) = &self.result {
                ui.add_space(2.0);
                match res {
                    Ok(r) => {
                        ui.colored_label(
                            egui::Color32::from_rgb(60, 170, 80),
                            format!(
                                "Done: converted {} methods in {} classes ({} kept as bytecode).",
                                r.converted_methods, r.converted_classes, r.skipped_methods
                            ),
                        );
                        ui.label(format!("Output jar: {}", r.output_jar.display()));
                        ui.label(format!(
                            "Cache: {} | analysis {:.2}s, codegen {:.2}s, rustc {:.2}s, embed {:.2}s, total {:.2}s",
                            if r.cache_hit { "hit" } else { "miss" },
                            r.phases.analysis, r.phases.codegen, r.phases.rustc, r.phases.embed, r.phases.total
                        ));
                    }
                    Err(e) => {
                        ui.colored_label(
                            egui::Color32::from_rgb(220, 70, 70),
                            format!("Error: {}", e),
                        );
                    }
                }
            }

            ui.add_space(4.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong("Log");
                if !self.running && !self.logs.is_empty() && ui.small_button("Clear").clicked() {
                    self.logs.clear();
                }
            });
            let log_height = (ui.available_height() - 12.0).max(100.0);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(log_height)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.logs.is_empty() {
                            ui.weak("No output yet.");
                        } else {
                            for line in &self.logs {
                                ui.monospace(line);
                            }
                        }
                    });
            });
        });
    }
}

pub fn launch(prefill: Option<Options>) -> Result<(), String> {
    cmd_out("launching GUI");
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([820.0, 720.0])
            .with_min_inner_size([640.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "j2n",
        native_options,
        Box::new(move |_cc| Ok(Box::new(App::from_prefill(prefill)))),
    )
    .map_err(|e| format!("GUI error: {}", e))
}
