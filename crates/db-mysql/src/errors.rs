//! Mapping from `mysql_async` errors to [`db_core::DbError`].
//!
//! Messages come from the server or the driver; neither includes the password
//! (the connection options are never formatted anywhere in this crate).

use db_core::{DbError, ErrorKind};
use mysql_async::{DriverError, Error, IoError};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Connect,
    Query,
}

/// Server error numbers that mean "the credentials were refused".
const AUTH_CODES: [u16; 4] = [
    1045, // ER_ACCESS_DENIED_ERROR
    1044, // ER_DBACCESS_DENIED_ERROR
    1698, // ER_ACCESS_DENIED_NO_PASSWORD_ERROR
    1251, // ER_NOT_SUPPORTED_AUTH_MODE
];

/// Server error numbers that mean the session or server connection is gone.
/// Errors that leave the session usable (1317 query interrupted, 3024 / 1969
/// query timeout, 1205 lock wait timeout, 1213 deadlock) are intentionally omitted.
const LOST_CODES: [u16; 7] = [
    1053, // ER_SERVER_SHUTDOWN
    1927, // MariaDB: ER_CONNECTION_KILLED
    2006, // CR_SERVER_GONE_ERROR
    2013, // CR_SERVER_LOST
    2055, // CR_SERVER_LOST_EXTENDED
    3169, // MySQL 8.0+: ER_SESSION_WAS_KILLED
    4031, // MySQL 8.0.24+: ER_CLIENT_INTERACTION_TIMEOUT
];

fn server_error_kind(code: u16, phase: Phase) -> ErrorKind {
    match phase {
        Phase::Connect if AUTH_CODES.contains(&code) => ErrorKind::Auth,
        Phase::Connect => ErrorKind::Connect,
        Phase::Query if LOST_CODES.contains(&code) => ErrorKind::Connect,
        Phase::Query => ErrorKind::Query,
    }
}

pub(crate) fn map_error(err: &Error, phase: Phase) -> DbError {
    match err {
        Error::Server(s) => {
            let kind = server_error_kind(s.code, phase);
            DbError::new(kind, s.message.clone()).with_code(i64::from(s.code))
        }
        Error::Io(IoError::Tls(e)) => DbError::new(ErrorKind::Tls, e.to_string()),
        Error::Io(e) => DbError::new(ErrorKind::Connect, e.to_string()),
        Error::Driver(d) => {
            let kind = match d {
                DriverError::NoClientSslFlagFromServer => ErrorKind::Tls,
                DriverError::UnknownAuthPlugin { .. }
                | DriverError::MysqlOldPasswordDisabled
                | DriverError::CleartextPluginDisabled
                | DriverError::InvalidParsecSalt => ErrorKind::Auth,
                // Wrong number of bound parameters: the caller's statement is wrong.
                DriverError::StmtParamsMismatch { .. } => ErrorKind::Query,
                DriverError::ConnectionClosed | DriverError::PoolDisconnected => ErrorKind::Connect,
                _ => ErrorKind::Internal,
            };
            let message = match d {
                DriverError::NoClientSslFlagFromServer => {
                    "TLS is required but the server does not offer it".to_string()
                }
                other => other.to_string(),
            };
            DbError::new(kind, message)
        }
        Error::Url(e) => DbError::new(ErrorKind::Internal, e.to_string()),
        Error::Other(e) => DbError::new(ErrorKind::Internal, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mysql_async::ServerError;

    #[test]
    fn maps_server_codes_by_phase() {
        let cases = [
            // Auth during connect
            (Phase::Connect, 1044, ErrorKind::Auth),
            (Phase::Connect, 1045, ErrorKind::Auth),
            (Phase::Connect, 1251, ErrorKind::Auth),
            (Phase::Connect, 1698, ErrorKind::Auth),
            // Non-auth during connect
            (Phase::Connect, 1040, ErrorKind::Connect),
            (Phase::Connect, 1053, ErrorKind::Connect),
            // Lost / shutdown / killed / idle timeout during query
            (Phase::Query, 1053, ErrorKind::Connect),
            (Phase::Query, 1927, ErrorKind::Connect),
            (Phase::Query, 2006, ErrorKind::Connect),
            (Phase::Query, 2013, ErrorKind::Connect),
            (Phase::Query, 2055, ErrorKind::Connect),
            (Phase::Query, 3169, ErrorKind::Connect),
            (Phase::Query, 4031, ErrorKind::Connect),
            // Errors that leave the session usable (incl. cancel 1317, timeouts 1969/3024)
            (Phase::Query, 1064, ErrorKind::Query),
            (Phase::Query, 1094, ErrorKind::Query),
            (Phase::Query, 1146, ErrorKind::Query),
            (Phase::Query, 1205, ErrorKind::Query),
            (Phase::Query, 1213, ErrorKind::Query),
            (Phase::Query, 1317, ErrorKind::Query),
            (Phase::Query, 1969, ErrorKind::Query),
            (Phase::Query, 3024, ErrorKind::Query),
        ];
        for (phase, code, want) in cases {
            let err = Error::Server(ServerError {
                code,
                message: "msg".into(),
                state: "HY000".into(),
            });
            let got = map_error(&err, phase);
            assert_eq!(got.kind, want, "code {code}");
            assert_eq!(got.code, Some(i64::from(code)), "code {code}");
        }
    }

    #[test]
    fn maps_driver_and_io_errors() {
        let io = Error::Io(IoError::Io(std::io::Error::new(
            std::io::ErrorKind::ConnectionReset,
            "reset",
        )));
        assert_eq!(map_error(&io, Phase::Query).kind, ErrorKind::Connect);
        assert_eq!(
            map_error(&Error::Driver(DriverError::ConnectionClosed), Phase::Query).kind,
            ErrorKind::Connect
        );
        assert_eq!(
            map_error(&Error::Driver(DriverError::PoolDisconnected), Phase::Query).kind,
            ErrorKind::Connect
        );
        assert_eq!(
            map_error(
                &Error::Driver(DriverError::StmtParamsMismatch {
                    required: 2,
                    supplied: 1
                }),
                Phase::Query
            )
            .kind,
            ErrorKind::Query
        );
        assert_eq!(
            map_error(
                &Error::Driver(DriverError::NoClientSslFlagFromServer),
                Phase::Connect
            )
            .kind,
            ErrorKind::Tls
        );
        assert_eq!(
            map_error(&Error::Driver(DriverError::PacketOutOfOrder), Phase::Query).kind,
            ErrorKind::Internal
        );
    }
}
