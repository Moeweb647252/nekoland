use std::process::ExitCode;

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("nekoland: {error:#}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> anyhow::Result<()> {
    init_logging();
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.first().map(String::as_str) == Some("msg") {
        args.remove(0);
        return nekoland::cli::msg(args);
    }
    if args.first().map(String::as_str) == Some("validate-config") {
        args.remove(0);
        return nekoland::cli::validate_config(args);
    }
    let options = nekoland::cli::Options::from_args(args).map_err(anyhow::Error::msg)?;
    nekoland::run(options)
}

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}
