mod bytecode;
mod classfile;
mod cli;
mod descriptor;
mod filter;
#[cfg(feature = "gui")]
mod gui;
mod pipeline;
mod runtime_rs;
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
        cli::CliAction::Run(opts) => {
            let mut log = |line: &str| println!("{}", line);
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
            #[cfg(feature = "gui")]
            {
                if let Err(e) = gui::launch(prefill) {
                    eprintln!("error: {}", e);
                    std::process::exit(1);
                }
            }
            #[cfg(not(feature = "gui"))]
            {
                let _ = prefill;
                eprintln!("error: this build of j2n was compiled without GUI support");
                std::process::exit(2);
            }
        }
    }
}
