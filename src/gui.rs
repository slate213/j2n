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

pub struct App {
    jar: String,
    output: String,
    whitelist: String,
    blacklist: String,
    annotations: bool,
    custom_lib_dir: String,
    plain_lib_name: String,
    keep_sources: bool,
    rustc: String,
    logs: Vec<String>,
    result: Option<Result<RunResult, String>>,
    running: bool,
    rx: Option<Receiver<Msg>>,
}

impl App {
    fn from_prefill(prefill: Option<Options>) -> Self {
        let mut app = App {
            jar: String::new(),
            output: String::new(),
            whitelist: String::new(),
            blacklist: String::new(),
            annotations: false,
            custom_lib_dir: String::new(),
            plain_lib_name: String::new(),
            keep_sources: false,
            rustc: String::new(),
            logs: Vec::new(),
            result: None,
            running: false,
            rx: None,
        };
        if let Some(o) = prefill {
            app.jar = o.jar.to_string_lossy().into_owned();
            app.output = o.output.to_string_lossy().into_owned();
            if let Some(p) = o.whitelist {
                app.whitelist = p.to_string_lossy().into_owned();
            }
            if let Some(p) = o.blacklist {
                app.blacklist = p.to_string_lossy().into_owned();
            }
            app.annotations = o.annotations;
            app.custom_lib_dir = o.custom_lib_dir.unwrap_or_default();
            app.plain_lib_name = o.plain_lib_name.unwrap_or_default();
            app.keep_sources = o.keep_sources;
            if let Some(p) = o.rustc {
                app.rustc = p.to_string_lossy().into_owned();
            }
        }
        app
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
        if self.running {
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
            whitelist: Self::opt_path(&self.whitelist),
            blacklist: Self::opt_path(&self.blacklist),
            annotations: self.annotations,
            custom_lib_dir: Self::opt_string(&self.custom_lib_dir),
            plain_lib_name: Self::opt_string(&self.plain_lib_name),
            keep_sources: self.keep_sources,
            rustc: Self::opt_path(&self.rustc),
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.logs.clear();
        self.result = None;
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
        if self.running {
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
            ui.label(
                egui::RichText::new("Drop a .jar file or an output folder anywhere in the window.")
                    .weak(),
            );
            ui.add_space(4.0);
            ui.separator();

            let enabled = !self.running;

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
                "White-list file",
                &mut self.whitelist,
                "(optional)",
                enabled,
                PickKind::File,
                "Only convert methods listed in this file",
            );
            path_row(
                ui,
                "Black-list file",
                &mut self.blacklist,
                "(optional)",
                enabled,
                PickKind::File,
                "Never convert methods listed in this file",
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
            });
            path_row(
                ui,
                "Custom lib dir",
                &mut self.custom_lib_dir,
                "native0",
                enabled,
                PickKind::None,
                "Directory inside the jar for the native library (not a host folder)",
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
            path_row(
                ui,
                "rustc path",
                &mut self.rustc,
                "rustc",
                enabled,
                PickKind::File,
                "Rust compiler to use (defaults to $J2N_RUSTC or rustc)",
            );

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
                    ui.label("Running...");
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
