//! Passwords live only in the system's credential store, one entry per saved connection, named
//! `Locus/connection/<id>`. Each system has its own file with the same three functions
//! (`write_target`, `read_target`, `delete_target`) and its `CredError`. Nothing here logs or
//! returns the secret in an error message.

#[cfg(not(windows))]
mod secret_service;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use secret_service as system;
#[cfg(windows)]
use windows as system;

pub use system::CredError;
use system::{delete_target, read_target, write_target};

fn target(conn_id: &str) -> String {
    format!("Locus/connection/{conn_id}")
}

pub fn write(conn_id: &str, user: &str, secret: &str) -> Result<(), CredError> {
    write_target(&target(conn_id), user, secret)
}

/// `Ok(None)` when no password is stored for the connection.
pub fn read(conn_id: &str) -> Result<Option<String>, CredError> {
    read_target(&target(conn_id))
}

pub fn delete(conn_id: &str) -> Result<(), CredError> {
    delete_target(&target(conn_id))
}

/// Target of the MCP server's bearer token.
const MCP_TOKEN_TARGET: &str = "Locus/mcp/token";

/// The MCP server's bearer token, `Ok(None)` when none was made yet.
pub fn read_mcp_token() -> Result<Option<String>, CredError> {
    read_target(MCP_TOKEN_TARGET)
}

pub fn write_mcp_token(token: &str) -> Result<(), CredError> {
    write_target(MCP_TOKEN_TARGET, "mcp", token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(
        not(windows),
        ignore = "needs a desktop session with an unlocked Secret Service"
    )]
    fn round_trip() {
        let id = format!(
            "selftest-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        write(&id, "u", "p@ss 密碼").unwrap();
        assert_eq!(read(&id).unwrap().as_deref(), Some("p@ss 密碼"));
        delete(&id).unwrap();
        assert_eq!(read(&id).unwrap(), None);
        delete(&id).unwrap();
    }
}
