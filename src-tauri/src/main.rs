#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn numeric_argument(args: &[String], name: &str, fallback: u64) -> u64 {
    args.iter()
        .position(|argument| argument == name)
        .and_then(|index| args.get(index + 1))
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(fallback)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args
        .iter()
        .any(|arg| arg.starts_with("--preview-profile=") || arg.starts_with("--profile="))
    {
        eprintln!("Use --profile followed by the profile ID as a separate argument.");
        std::process::exit(1);
    }
    // `--profile` is primary; `--preview-profile` is a backward-compatible
    // alias (existing startup entries and shortcuts keep working). Mixing
    // or repeating either spelling is rejected as ambiguous.
    let mut profile_flags = args
        .iter()
        .enumerate()
        .filter(|(_, arg)| *arg == "--profile" || *arg == "--preview-profile");
    let profile = match profile_flags.next() {
        None => None,
        Some((index, _)) => match args.get(index + 1) {
            Some(value) if !value.starts_with("--") && profile_flags.next().is_none() => {
                Some(value.as_str())
            }
            _ => {
                eprintln!("Specify a single --profile followed by its ID.");
                std::process::exit(1);
            }
        },
    };
    let portable = args.iter().any(|arg| arg == "--portable");

    if args.iter().any(|argument| argument == "--isolation-report") {
        if let Err(error) = signal_lib::print_isolation_report(profile, portable) {
            eprintln!("SIGNAL isolation report failed: {error}");
            std::process::exit(1);
        }
        return;
    }

    if args.iter().any(|argument| argument == "--benchmark") {
        if profile.is_some() || portable {
            eprintln!("The benchmark requires disposable mode.");
            std::process::exit(1);
        }
        let iterations = numeric_argument(&args, "--iterations", 20) as usize;
        let interval = numeric_argument(&args, "--interval-ms", 250);
        if let Err(error) = signal_lib::run_benchmark(iterations, interval) {
            eprintln!("SIGNAL benchmark failed: {error}");
            std::process::exit(1);
        }
        return;
    }

    signal_lib::run(profile, portable);
}
