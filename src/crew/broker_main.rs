//! Standalone stdio entry point for kiri's specialist MCP broker.
//! Engines launched by kiri are pointed at this small helper through ephemeral per-session config.

#[path = "../motor/trim.rs"]
pub mod trim_shared;

mod motor {
    pub use crate::trim_shared as trim;

    // The stdio helper does not expose repo planning; these compile-time stubs keep broker.rs shared.
    #[allow(dead_code)]
    pub mod native {
        pub mod cancel {
            #[derive(Default)]
            pub struct Cancel;
        }

        pub mod client {
            use serde_json::Value;

            /// The standalone MCP helper uses stubs here instead of the full repository-planning client.
            #[cfg(test)]
            pub const STANDALONE_STUB: bool = true;

            #[derive(Default)]
            pub struct ClientConfig {
                pub base_url: String,
                pub model: String,
                pub effort: Option<String>,
            }
            impl ClientConfig {
                pub fn for_model(_model: &str) -> Self { Self::default() }
            }
            pub fn supported_efforts(_model: &str) -> &'static [&'static str] { &[] }
            pub fn vercel_api_key() -> Option<String> { None }
            pub fn api_key_for_base(_base_url: &str) -> Result<Option<String>, String> { Ok(None) }
            pub fn request_body(_config: &ClientConfig, _messages: &[Value], _tools: &[Value]) -> Value { Value::Null }
            pub fn stream(
                _config: &ClientConfig,
                _body: &Value,
                _delta: impl FnMut(StreamDelta),
                _cancel: &super::cancel::Cancel,
            ) -> Result<StreamResult, String> {
                Err("repository planning is unavailable in the standalone MCP helper".into())
            }
            pub struct StreamResult { pub text: String, pub tool_calls: Vec<ToolCall> }
            pub struct StreamDelta;
            pub struct ToolCall { pub id: String, pub name: String, pub arguments: String }
            impl ToolCall {
                pub fn input(&self) -> Result<Value, String> {
                    serde_json::from_str(&self.arguments).map_err(|error| error.to_string())
                }
            }
        }
    }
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
