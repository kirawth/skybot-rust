use std::process::ExitCode;

use skybot::config::Config;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    // Without the file, the variables have to be set in some other way, as Docker does.
    dotenvy::dotenv().ok();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let result = match Config::read(|name| std::env::var(name).ok()) {
        Ok(config) => skybot::run(config).await,
        Err(problems) => Err(problems.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("SkyBot stopped.\n{error}");
            ExitCode::FAILURE
        }
    }
}
