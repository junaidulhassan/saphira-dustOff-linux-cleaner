mod app;
mod engine;
mod ui;

use std::process::ExitCode;

fn print_scan() -> ExitCode {
    let settings = engine::store::Settings::load();
    let options = engine::scanner::ScanOptions {
        cache_age_days: settings.cache_age_days as u64,
        temp_age_days: settings.temp_age_days as u64,
        log_age_days: settings.log_age_days as u64,
        include_packages: settings.include_packages,
    };
    let (events, _cancel) = engine::scanner::spawn(options);
    while let Ok(event) = events.recv_blocking() {
        if let engine::scanner::ScanEvent::Finished(report) = event {
            for category in report.non_empty() {
                println!(
                    "{:<28} {:>10}  ({} items)",
                    category.id.info().title,
                    engine::format::size(category.bytes()),
                    category.items.len()
                );
            }
            println!(
                "{:<28} {:>10}  (scanned in {})",
                "Total reclaimable",
                engine::format::size(report.total_bytes()),
                engine::format::duration_ms(report.duration_ms)
            );
            println!("Nothing was removed. Open Saphira DustOff to review and clean.");
            return ExitCode::SUCCESS;
        }
    }
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("--privileged-helper") => {
            let Some(plan) = args.get(2) else {
                return ExitCode::from(2);
            };
            return ExitCode::from(engine::helper::run(plan) as u8);
        }
        Some("--version") => {
            println!("Saphira DustOff {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--scan") => return print_scan(),
        Some("--help") | Some("-h") => {
            println!("Usage: saphira-dustoff [--scan | --version | --help]");
            println!("  --scan      Report reclaimable space without removing anything");
            println!("  --version   Show the version");
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("Saphira DustOff runs as a regular user and asks for administrator permission only when needed.");
        return ExitCode::FAILURE;
    }
    if app::run() == gtk::glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
