#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    ferrotex_server::launcher::run_cli(false).await
}
