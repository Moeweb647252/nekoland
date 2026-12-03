use std::io::Write;

fn main() -> anyhow::Result<()> {
    let names: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(!names.is_empty(), "at least one bus name is required");
    zbus::block_on(async {
        let connection = zbus::Connection::session().await?;
        for name in names {
            connection.request_name(name.as_str()).await?;
        }
        println!("ready");
        std::io::stdout().flush()?;
        std::future::pending::<()>().await;
        #[allow(unreachable_code)]
        Ok::<(), anyhow::Error>(())
    })?;
    Ok(())
}
