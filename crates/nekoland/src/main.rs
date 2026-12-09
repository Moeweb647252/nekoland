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
    use tracing_subscriber::{filter::Targets, prelude::*};
    let filter = std::env::var("RUST_LOG")
        .ok()
        .and_then(|value| parse_log_filter(&value))
        .unwrap_or_else(|| Targets::new().with_default(tracing::level_filters::LevelFilter::INFO));
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::level_filters::LevelFilter::TRACE)
        .finish()
        .with(filter)
        .try_init();
}

fn parse_log_filter(value: &str) -> Option<tracing_subscriber::filter::Targets> {
    value.parse().ok().or_else(|| {
        // `Targets` requires a level for each target; `nekoland=debug,warn`
        // means "nekoland at debug, everyone else at warn".
        let (targets, default) = value.rsplit_once(',')?;
        let default = default
            .parse::<tracing::level_filters::LevelFilter>()
            .ok()?;
        format!("{targets},{default}").parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::parse_log_filter;

    #[test]
    fn rust_log_accepts_a_trailing_default_level() {
        use tracing_subscriber::filter::{LevelFilter, Targets};

        let filter = parse_log_filter("nekoland=debug,warn").expect("target syntax");
        assert_eq!(
            filter,
            Targets::new()
                .with_default(LevelFilter::WARN)
                .with_target("nekoland", LevelFilter::DEBUG)
        );
        assert!(parse_log_filter("warn").is_some());
    }
}
