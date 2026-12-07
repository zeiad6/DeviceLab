//! Thin binary wrapper; all logic lives in the library so it can be tested.

#[tokio::main]
async fn main() -> std::process::ExitCode {
    devicelab_cli::main_entry().await
}
