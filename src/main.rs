mod bytecode;
mod classfile;
mod cli;
mod deps;
mod descriptor;
mod filter;
mod gui;
mod loader;
mod obfuscate;
mod pipeline;
mod runtime_rs;
mod settings;
mod translate;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let action = match cli::parse(&args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {}\n\nTry 'j2n --help' for usage.", e);
            std::process::exit(2);
        }
    };
    match action {
        cli::CliAction::Help => print!("{}", cli::HELP_TEXT),
        cli::CliAction::Version => println!("j2n {}", env!("CARGO_PKG_VERSION")),
        cli::CliAction::InstallDeps { rustc, linker } => {
            use std::io::Write;
            let mut log = |line: &str| {
                println!("{}", line);
                let _ = std::io::stdout().flush();
            };
            if let Err(e) = deps::install(rustc.as_deref(), linker.as_deref(), &mut log) {
                eprintln!("error: {}", e);
                std::process::exit(1);
            }
            let status = deps::status(rustc.as_deref(), linker.as_deref());
            let detected_linker = deps::detected_linker_path(linker.as_deref());
            settings::save(
                status.rustc.as_deref(),
                detected_linker.as_deref(),
            );
        }
        cli::CliAction::Run(opts) => {
            use std::io::Write;
            let mut log = |line: &str| {
                println!("{}", line);
                let _ = std::io::stdout().flush();
            };
            match pipeline::run(&opts, &mut log) {
                Ok(res) => {
                    log(&format!(
                        "Converted {} methods in {} classes ({} kept as bytecode)",
                        res.converted_methods, res.converted_classes, res.skipped_methods
                    ));
                    if let Some(lib) = &res.native_lib {
                        if opts.plain_lib_name.is_some() && !opts.keep_sources {
                            log(&format!("Native library copied to {}", lib.display()));
                        }
                    }
                }
                Err(e) => {
                    eprintln!("error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        cli::CliAction::Gui(prefill) => {
            if let Err(e) = gui::launch(prefill) {
                eprintln!("error: {}", e);
                std::process::exit(1);
            }
        }
    }
}
