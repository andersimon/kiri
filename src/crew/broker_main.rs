//! Standalone stdio entry point for kiri's specialist MCP broker.
//! Engines launched by kiri are pointed at this small helper through ephemeral per-session config.

#[path = "../motor/trim.rs"]
pub mod trim_shared;

mod motor {
    pub use crate::trim_shared as trim;
}

#[path = "broker.rs"]
mod broker;

fn main() {
    let config = broker::BrokerConfig::from_args(std::env::args());
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    if let Err(error) = broker::serve(stdin.lock(), &mut stdout, &config) {
        let _ = writeln_error(&error);
    }
}

fn writeln_error(error: &std::io::Error) -> std::io::Result<()> {
    eprintln!("kiri-crew-broker: {error}");
    Ok(())
}
