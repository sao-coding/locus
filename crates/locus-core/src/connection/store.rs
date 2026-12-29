//! Saved connections: metadata in `<data folder>\connections.json`,
//! passwords in Credential Manager (see `creds`). The JSON never holds a
//! password field at all.

use crate::connection::creds;
use db_core::{ConnectOptions, TlsMode};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tls {
    #[default]
    Required,
    /// Encrypted, certificate not verified.
    Unverified,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DbKind {
    #[default]
    Mysql,
    Postgres,
    /// Through the Go sidecar; `database` is the service name.
    Oracle,
    /// A file: the path is in `database`; no host, user or password.
    Sqlite,
    /// Microsoft SQL Server, through the Go sidecar (go-mssqldb).
    #[serde(rename = "sqlserver")]
    SqlServer,
    /// Not SQL: own views (`crates/app/src/redis`). `database` holds the DB index (0-15), `user` the ACL user.
    Redis,
}

impl DbKind {
    pub fn default_port(self) -> u16 {
        crate::connection::engine::spec(self).default_port
    }
}

/// Environment tag of a connection, shown as a badge (no locking here).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Env {
    Local,
    #[default]
    Dev,
    Staging,
    Team,
    Prod,
}

impl Env {
    /// Badge text (the mockup's short forms).
    pub fn badge(self) -> &'static str {
        match self {
            Env::Local => "LOCAL",
            Env::Dev => "DEV",
            Env::Staging => "STG",
            Env::Team => "TEAM",
            Env::Prod => "PROD",
        }
    }
}

/// What the built-in MCP server may do on a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpAccess {
    /// The connection is invisible to MCP clients.
    Off,
    /// Reads only: writes and DDL are refused before anything is sent.
    ReadOnly,
    /// Reads and writes (Production writes still ask in Locus first).
    ReadWrite,
}

impl McpAccess {
    /// The access a connection has when the user never chose one:
    /// read-write everywhere except Production, which is read-only.
    pub fn default_for(env: Env) -> McpAccess {
        match env {
            Env::Prod => McpAccess::ReadOnly,
            Env::Local | Env::Dev | Env::Staging | Env::Team => McpAccess::ReadWrite,
        }
    }

    /// Short stable name (`off`, `read-only`, `read-write`) for tool output.
    pub fn label(self) -> &'static str {
        match self {
            McpAccess::Off => "off",
            McpAccess::ReadOnly => "read-only",
            McpAccess::ReadWrite => "read-write",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedConnection {
    #[serde(default)]
    pub kind: DbKind,
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(default)]
    pub tls: Tls,
    /// SQL Server only: accept a certificate with a negative serial number.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_legacy_certs: bool,
    /// Oracle only: the program name reported to the server
    /// (`v$session.program`), so a connection can pass a logon trigger that
    /// admits only named client programs. Empty/unset keeps the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// SQL Server only: sign in as the Windows account that runs Locus. `user`
    /// is empty and no password is stored. Off (a SQL Server login) is not written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub windows_auth: bool,
    /// Accent colour `#rrggbb` used for the badge, tab marker and picker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Icon name (component icon set or a database engine logo); `None` = initials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Environment tag (badge). Missing in older files = Dev.
    #[serde(default)]
    pub env: Env,
    /// SQLite only: open the file read-only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    /// Jump host the database is reached through (secret in Credential Manager).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<crate::connection::sshcfg::SshConfig>,
    /// MCP access chosen in the connection dialog; `None` = the default of `env`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<McpAccess>,
}

impl SavedConnection {
    /// What MCP clients may do on this connection (Redis has no SQL: always off).
    pub fn mcp_access(&self) -> McpAccess {
        if !crate::connection::engine::spec(self.kind).supports_mcp {
            return McpAccess::Off;
        }
        self.mcp.unwrap_or_else(|| McpAccess::default_for(self.env))
    }

    /// The connection itself refuses every write: a SQLite file opened read-only.
    /// (A locked Production connection is different: it can be unlocked.)
    pub fn refuses_writes(&self) -> bool {
        crate::connection::engine::spec(self.kind).uses_file_path && self.read_only
    }

    /// Signs in as the Windows account that runs Locus: no user, no password.
    pub fn uses_windows_auth(&self) -> bool {
        self.windows_auth && crate::connection::engine::spec(self.kind).supports_windows_auth
    }

    pub fn options(&self, password: String) -> ConnectOptions {
        let windows_auth = self.uses_windows_auth();
        let (user, password) = if windows_auth {
            Default::default()
        } else {
            (self.user.clone(), password)
        };
        ConnectOptions {
            host: self.host.clone(),
            port: self.port,
            user,
            password,
            database: self.database.clone(),
            tls: match self.tls {
                Tls::Required => TlsMode::Require,
                Tls::Unverified => TlsMode::RequireUnverified,
                Tls::Disabled => TlsMode::Disabled,
            },
            allow_legacy_certs: self.allow_legacy_certs,
            program: self.program.clone(),
            windows_auth,
            server_spn: None,
        }
    }

    pub fn subtitle(&self) -> String {
        if crate::connection::engine::spec(self.kind).uses_file_path {
            return self.database.clone().unwrap_or_default();
        }
        if !crate::connection::engine::spec(self.kind).is_sql {
            return format!(
                "{}:{}/{}",
                self.host,
                self.port,
                self.database.as_deref().unwrap_or("0")
            );
        }
        if self.uses_windows_auth() {
            return format!("{}:{}", self.host, self.port);
        }
        format!("{}@{}:{}", self.user, self.host, self.port)
    }
}

/// Where connections go. Bench mode uses `Memory` so it never touches the
/// user's files or Credential Manager.
#[derive(Clone)]
pub enum Store {
    Disk,
    Memory {
        passwords: Vec<(String, String)>,
        persist: bool,
    },
}

#[derive(Debug)]
pub enum StoreError {
    Io(std::io::Error),
    Credential(creds::CredError),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "{e}"),
            StoreError::Credential(e) => write!(f, "{e}"),
        }
    }
}

impl Store {
    /// Whether Spaces and connections are written to disk. The demo scene
    /// with `LOCUS_DATA_DIR` set (UI tests) persists, with passwords in memory.
    pub fn persists(&self) -> bool {
        matches!(self, Store::Disk | Store::Memory { persist: true, .. })
    }

    pub fn load(&self) -> Vec<SavedConnection> {
        match self {
            Store::Memory { persist: false, .. } => Vec::new(),
            Store::Disk | Store::Memory { persist: true, .. } => {
                locus_settings::datafile::load_named("connections.json").unwrap_or_default()
            }
        }
    }

    pub fn save_list(&self, list: &[SavedConnection]) -> Result<(), StoreError> {
        if !self.persists() {
            return Ok(());
        }
        let dir = locus_paths::data_dir().ok_or_else(|| {
            StoreError::Io(std::io::Error::other(
                "no data folder: APPDATA (HOME on Linux) is not set and there is no portable data folder",
            ))
        })?;
        std::fs::create_dir_all(&dir).map_err(StoreError::Io)?;
        let bytes = serde_json::to_vec_pretty(list).map_err(|e| StoreError::Io(e.into()))?;
        locus_settings::write_atomic(&dir.join("connections.json"), &bytes).map_err(StoreError::Io)
    }

    /// `None` keeps whatever password is stored.
    pub fn set_password(
        &mut self,
        c: &SavedConnection,
        password: Option<&str>,
    ) -> Result<(), StoreError> {
        // A SQLite file has no password: never store one.
        if !crate::connection::engine::spec(c.kind).has_password {
            return Ok(());
        }
        self.set_ssh_secret(c)?;
        // The Windows account needs no password: drop the one of an earlier SQL Server login.
        if c.uses_windows_auth() {
            match self {
                Store::Disk => creds::delete(&c.id).map_err(StoreError::Credential)?,
                Store::Memory { passwords, .. } => passwords.retain(|(id, _)| id != &c.id),
            }
            return Ok(());
        }
        let Some(pw) = password else { return Ok(()) };
        match self {
            Store::Disk => creds::write(&c.id, &c.user, pw).map_err(StoreError::Credential),
            Store::Memory { passwords, .. } => {
                passwords.retain(|(id, _)| id != &c.id);
                passwords.push((c.id.clone(), pw.to_string()));
                Ok(())
            }
        }
    }

    /// Stores the SSH password / passphrase typed in the form (Credential Manager only).
    fn set_ssh_secret(&mut self, c: &SavedConnection) -> Result<(), StoreError> {
        if let (Store::Disk, Some(s)) = (&*self, c.ssh.as_ref().and_then(|s| s.secret.as_deref())) {
            creds::write(
                &crate::connection::sshcfg::SshConfig::secret_id(&c.id),
                &c.user,
                s,
            )
            .map_err(StoreError::Credential)?;
        }
        Ok(())
    }

    pub fn password(&self, id: &str) -> Result<Option<String>, StoreError> {
        match self {
            Store::Disk => creds::read(id).map_err(StoreError::Credential),
            Store::Memory { passwords, .. } => Ok(passwords
                .iter()
                .find(|(i, _)| i == id)
                .map(|(_, p)| p.clone())),
        }
    }

    pub fn has_password(&self, id: &str) -> bool {
        matches!(self.password(id), Ok(Some(_)))
    }

    pub fn delete(&mut self, id: &str) -> Result<(), StoreError> {
        match self {
            Store::Disk => {
                if let Err(e) = creds::delete(&crate::connection::sshcfg::SshConfig::secret_id(id))
                {
                    log::warn!("ssh secret of connection {id} could not be deleted: {e}");
                }
                creds::delete(id).map_err(StoreError::Credential)
            }
            Store::Memory { passwords, .. } => {
                passwords.retain(|(i, _)| i != id);
                Ok(())
            }
        }
    }
}

/// A new opaque id (UUID v7, 32 hex digits, time-ordered). Ids written by older
/// builds are other opaque strings and stay valid.
pub fn new_id() -> String {
    uuid::Uuid::now_v7().simple().to_string()
}

/// Parses `mysql://user:pass@host:port/db` (bench mode). Returns the
/// connection and its password separately.
pub fn parse_dsn(dsn: &str) -> Option<(SavedConnection, String)> {
    parse_url(dsn).filter(|(c, _)| c.kind == DbKind::Mysql)
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        // `get`: a `%` before a non-ASCII letter must not cut it in half.
        if b[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether a SQL Server URL's query asks for the Windows account, in the spelling of
/// the common drivers: `trusted_connection=yes` (ODBC), `integrated security=sspi`
/// (.NET), `integratedSecurity=true` (JDBC), `authenticator=winsspi` (go-mssqldb).
fn integrated_security(query: &str) -> bool {
    query.split('&').any(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(&key.replace('+', " ")).to_ascii_lowercase();
        let value = pct_decode(value).to_ascii_lowercase();
        match key.as_str() {
            "trusted_connection" | "integrated security" | "integratedsecurity" => {
                matches!(value.as_str(), "yes" | "true" | "sspi")
            }
            "authenticator" => value == "winsspi",
            _ => false,
        }
    })
}

/// Everything but letters, digits, `-._~` and `keep` as `%XX`.
fn pct_encode(s: &str, keep: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) || keep.as_bytes().contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The connection as a URL that [`parse_url`] reads back, to hand to someone else.
/// What a URL cannot carry (SSH tunnel, Oracle program name, ...) is left out.
/// The result holds `password`: never log or store it.
pub fn to_url(c: &SavedConnection, password: Option<&str>) -> String {
    let secret = password.filter(|p| !p.is_empty());
    write_url(c, secret.map(|p| pct_encode(p, "")))
}

/// [`to_url`] with dots in the password's place, for the screen: it needs no password.
pub fn masked_url(c: &SavedConnection) -> String {
    write_url(c, Some("••••••••".into()))
}

/// `secret` goes in as it is: already encoded, or a mask.
fn write_url(c: &SavedConnection, secret: Option<String>) -> String {
    let spec = crate::connection::engine::spec(c.kind);
    let database = c.database.as_deref().unwrap_or_default();
    if spec.uses_file_path {
        // Windows paths read better, and work as well, with forward slashes.
        let drive = database.as_bytes().get(1) == Some(&b':');
        let path = if drive || database.starts_with(r"\\") {
            database.replace('\\', "/")
        } else {
            database.to_string()
        };
        return format!("{}:///{}", spec.id, pct_encode(&path, "/:"));
    }
    let scheme = match spec.tls_url_scheme {
        Some(tls) if c.tls != Tls::Disabled => tls,
        _ => spec.url_schemes[0],
    };
    let mut url = format!("{scheme}://");
    if !c.uses_windows_auth() {
        let user = pct_encode(&c.user, "");
        match secret.filter(|_| spec.has_password) {
            Some(secret) => url.push_str(&format!("{user}:{secret}@")),
            None if !user.is_empty() => url.push_str(&format!("{user}@")),
            None => {}
        }
    }
    let host = c.host.trim_start_matches('[').trim_end_matches(']');
    if host.contains(':') {
        url.push_str(&format!("[{}]", host.replace('%', "%25")));
    } else {
        url.push_str(host);
    }
    url.push_str(&format!(":{}", c.port));
    if !database.is_empty() {
        url.push_str(&format!("/{}", pct_encode(database, "")));
    }
    let mut query = Vec::new();
    if c.uses_windows_auth() {
        query.push("trusted_connection=yes");
    }
    // `prefer` and `PREFERRED` stand for "encrypted, not verified": the `require` of
    // these drivers is read as verified, so that no pasted URL gets weaker than before.
    let tls = match (c.kind, c.tls) {
        (DbKind::Postgres, Tls::Required) => "sslmode=verify-full",
        (DbKind::Postgres, Tls::Unverified) => "sslmode=prefer",
        (DbKind::Postgres, Tls::Disabled) => "sslmode=disable",
        (DbKind::Mysql, Tls::Required) => "ssl-mode=VERIFY_IDENTITY",
        (DbKind::Mysql, Tls::Unverified) => "ssl-mode=PREFERRED",
        (DbKind::Mysql, Tls::Disabled) => "ssl-mode=DISABLED",
        (DbKind::SqlServer, Tls::Required) => "encrypt=true&trustServerCertificate=false",
        (DbKind::SqlServer, Tls::Unverified) => "encrypt=true&trustServerCertificate=true",
        (DbKind::SqlServer, Tls::Disabled) => "encrypt=false",
        (DbKind::Oracle, Tls::Required) => "ssl=true",
        (DbKind::Oracle, Tls::Unverified) => "ssl=true&ssl+verify=false",
        (DbKind::Oracle, Tls::Disabled) => "ssl=false",
        (DbKind::Redis, Tls::Unverified) => "ssl_cert_reqs=none",
        (DbKind::Redis | DbKind::Sqlite, _) => "",
    };
    if !tls.is_empty() {
        query.push(tls);
    }
    if !query.is_empty() {
        url.push_str(&format!("?{}", query.join("&")));
    }
    url
}

struct UrlParts<'a> {
    engine: &'static crate::connection::engine::EngineSpec,
    scheme: String,
    auth: &'a str,
    /// Host, port and database.
    hostpart: &'a str,
    query: &'a str,
}

fn split_url(url: &str) -> Option<UrlParts<'_>> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let engine = crate::connection::engine::specs()
        .iter()
        .find(|engine| engine.url_schemes.contains(&scheme.as_str()))?;
    let (auth, hostpart) = match rest.rsplit_once('@') {
        Some((a, h)) => (a, h),
        None => ("", rest),
    };
    let (hostpart, query) = hostpart.split_once('?').unwrap_or((hostpart, ""));
    Some(UrlParts {
        engine,
        scheme,
        auth,
        hostpart,
        query,
    })
}

/// The TLS choice a URL states, by its scheme (`rediss`) or by the engine's usual
/// parameter; `None` when it says nothing and the reader's default stands.
pub fn url_tls(url: &str) -> Option<Tls> {
    let parts = split_url(url)?;
    let value = |name: &str| {
        parts.query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            pct_decode(&key.replace('+', " "))
                .eq_ignore_ascii_case(name)
                .then(|| pct_decode(value).to_ascii_lowercase())
        })
    };
    let yes = |v: &str| matches!(v, "true" | "yes" | "enable");
    let no = |v: &str| matches!(v, "false" | "no" | "disable");
    match parts.engine.kind {
        DbKind::Postgres => match value("sslmode")?.as_str() {
            "disable" => Some(Tls::Disabled),
            "prefer" => Some(Tls::Unverified),
            "require" | "verify-ca" | "verify-full" => Some(Tls::Required),
            _ => None,
        },
        DbKind::Mysql => match value("ssl-mode").or_else(|| value("sslmode"))?.as_str() {
            "disabled" => Some(Tls::Disabled),
            "preferred" => Some(Tls::Unverified),
            "required" | "verify_ca" | "verify_identity" => Some(Tls::Required),
            _ => None,
        },
        DbKind::SqlServer => {
            let encrypt = value("encrypt").unwrap_or_default();
            if no(&encrypt) || encrypt == "optional" {
                Some(Tls::Disabled)
            } else if value("trustservercertificate").is_some_and(|v| yes(&v)) {
                Some(Tls::Unverified)
            } else {
                (yes(&encrypt) || matches!(encrypt.as_str(), "strict" | "mandatory"))
                    .then_some(Tls::Required)
            }
        }
        DbKind::Oracle => match value("ssl")?.as_str() {
            v if no(v) => Some(Tls::Disabled),
            v if yes(v) => Some(if value("ssl verify").is_some_and(|v| no(&v)) {
                Tls::Unverified
            } else {
                Tls::Required
            }),
            _ => None,
        },
        DbKind::Redis => (parts.engine.tls_url_scheme == Some(parts.scheme.as_str())).then(|| {
            if value("ssl_cert_reqs").as_deref() == Some("none") {
                Tls::Unverified
            } else {
                Tls::Required
            }
        }),
        DbKind::Sqlite => None,
    }
}

/// Parses a pasted connection URL: `mysql://` / `mariadb://`,
/// `postgres://` / `postgresql://`, `oracle://user:pass@host:port/SERVICE`.
/// User, password and database may be percent-encoded; the port defaults per engine,
/// an IPv6 address is in brackets. TLS is off unless the URL states it ([`url_tls`]).
/// A SQL Server URL without a user that asks for integrated security
/// ([`integrated_security`]) signs in with the Windows account.
pub fn parse_url(url: &str) -> Option<(SavedConnection, String)> {
    let url = url.trim();
    if let Some(path) = db_sqlite::path_from_url(url) {
        return Some((sqlite_connection(&path), String::new()));
    }
    let UrlParts {
        engine,
        auth,
        hostpart,
        query,
        ..
    } = split_url(url)?;
    let kind = engine.kind;
    let (user, pass) = auth.split_once(':').unwrap_or((auth, ""));
    let (hostport, db) = hostpart.split_once('/').unwrap_or((hostpart, ""));
    let (host, port) = if let Some(v6) = hostport.strip_prefix('[') {
        // `[::1]:5432`: the brackets are the URL's, not the address's.
        let (host, rest) = v6.split_once(']')?;
        let port = match rest.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None if rest.is_empty() => kind.default_port(),
            None => return None,
        };
        (host.replace("%25", "%"), port)
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse().ok()?),
            None => (hostport.to_string(), kind.default_port()),
        }
    };
    if host.is_empty() {
        return None;
    }
    let c = SavedConnection {
        env: Default::default(),
        kind,
        id: "bench".into(),
        name: "bench".into(),
        host: host.clone(),
        port,
        user: pct_decode(user),
        database: (!db.is_empty()).then(|| pct_decode(db)),
        tls: url_tls(url).unwrap_or(Tls::Disabled),
        allow_legacy_certs: false,
        program: None,
        windows_auth: engine.supports_windows_auth && user.is_empty() && integrated_security(query),
        color: None,
        icon: None,
        read_only: false,
        ssh: None,
        mcp: None,
    };
    let mut c = c;
    if kind == DbKind::Redis {
        // `redis://:pw/3`: the path is the DB index (0-15).
        c.database = Some(
            db.parse::<u8>()
                .ok()
                .filter(|d| *d <= 15)
                .unwrap_or(0)
                .to_string(),
        );
        c.name = host;
    }
    Some((c, pct_decode(pass)))
}

/// A SQLite connection for a file path: no host, user, port or password.
pub fn sqlite_connection(path: &str) -> SavedConnection {
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    SavedConnection {
        env: Default::default(),
        kind: DbKind::Sqlite,
        id: "bench".into(),
        name,
        host: String::new(),
        port: 0,
        user: String::new(),
        database: Some(path.to_string()),
        tls: Tls::Disabled,
        allow_legacy_certs: false,
        program: None,
        windows_auth: false,
        color: None,
        icon: None,
        read_only: false,
        ssh: None,
        mcp: None,
    }
}

#[cfg(test)]
mod url_tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn urls() {
        let (c, p) = parse_url("postgresql://bob:p%40ss@db.local/app?sslmode=require").unwrap();
        assert_eq!(
            (
                c.kind,
                c.port,
                c.user.as_str(),
                p.as_str(),
                c.database.as_deref()
            ),
            (DbKind::Postgres, 5432, "bob", "p@ss", Some("app"))
        );
        let (c, _) = parse_url("oracle://scott:x@10.0.0.1:1526/ORCLPDB1").unwrap();
        assert_eq!(
            (c.kind, c.port, c.database.as_deref()),
            (DbKind::Oracle, 1526, Some("ORCLPDB1"))
        );
        let (c, _) = parse_url("rediss://:secret@127.0.0.1/2").unwrap();
        assert_eq!((c.kind, c.tls), (DbKind::Redis, Tls::Required));
        let (c, _) = parse_url("mariadb://root@127.0.0.1").unwrap();
        assert_eq!(
            (c.kind, c.port, c.user.as_str()),
            (DbKind::Mysql, 3306, "root")
        );
        assert!(parse_url("http://x").is_none());
    }

    #[::core::prelude::v1::test]
    fn sqlite_urls_and_no_password() {
        let (c, p) = parse_url("sqlite:///C:/data/my%20file.db").unwrap();
        assert_eq!(
            (c.kind, c.database.as_deref(), c.name.as_str(), p.as_str()),
            (DbKind::Sqlite, Some("C:/data/my file.db"), "my file.db", "")
        );
        assert_eq!((c.host.as_str(), c.port, c.user.as_str()), ("", 0, ""));
        assert_eq!(c.subtitle(), "C:/data/my file.db");
        assert!(parse_url("sqlite://").is_none());
        // The saved JSON has no host / password for it, and read_only survives.
        let mut c = c;
        c.read_only = true;
        let s = serde_json::to_string(&c).unwrap();
        assert!(
            s.contains(r#""kind":"sqlite""#)
                && s.contains(r#""read_only":true"#)
                && !s.contains("password"),
            "{s}"
        );
        assert!(
            serde_json::from_str::<SavedConnection>(&s)
                .unwrap()
                .read_only
        );
        c.read_only = false;
        assert!(!serde_json::to_string(&c).unwrap().contains("read_only"));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dsn() {
        let (c, p) = super::parse_dsn("mysql://u:p:w@127.0.0.1:3307/bench").unwrap();
        assert_eq!(
            (c.user.as_str(), p.as_str(), c.port, c.database.as_deref()),
            ("u", "p:w", 3307, Some("bench"))
        );
    }

    #[test]
    fn json_has_no_password() {
        let (c, _) = super::parse_dsn("mysql://u:secret@h:1/d").unwrap();
        let s = serde_json::to_string(&[c]).unwrap();
        assert!(!s.contains("secret") && !s.contains("password"), "{s}");
    }
}

#[cfg(test)]
mod kind_tests {
    use super::*;

    #[test]
    fn legacy_certs_default_off_round_trips_and_reaches_options() {
        let old: SavedConnection =
            serde_json::from_str(r#"{"id":"a","name":"n","host":"h","port":1433,"user":"u"}"#)
                .unwrap();
        assert!(!old.allow_legacy_certs);
        assert!(!old.options(String::new()).allow_legacy_certs);
        // Off is not written, so existing files stay as they are.
        assert!(
            !serde_json::to_string(&old)
                .unwrap()
                .contains("allow_legacy_certs")
        );

        let mut c = old;
        c.allow_legacy_certs = true;
        let s = serde_json::to_string(&c).unwrap();
        assert!(s.contains(r#""allow_legacy_certs":true"#));
        let back: SavedConnection = serde_json::from_str(&s).unwrap();
        assert!(back.allow_legacy_certs);
        assert!(back.options(String::new()).allow_legacy_certs);
    }

    #[test]
    fn program_name_default_none_round_trips_and_reaches_options() {
        let old: SavedConnection =
            serde_json::from_str(r#"{"id":"a","name":"n","host":"h","port":1521,"user":"u"}"#)
                .unwrap();
        assert!(old.program.is_none());
        assert!(old.options(String::new()).program.is_none());
        // Unset is not written, so existing files stay as they are.
        assert!(!serde_json::to_string(&old).unwrap().contains("program"));

        let mut c = old;
        c.program = Some("sqlplus.exe".into());
        let s = serde_json::to_string(&c).unwrap();
        assert!(s.contains(r#""program":"sqlplus.exe""#));
        let back: SavedConnection = serde_json::from_str(&s).unwrap();
        assert_eq!(back.program.as_deref(), Some("sqlplus.exe"));
        assert_eq!(
            back.options(String::new()).program.as_deref(),
            Some("sqlplus.exe")
        );
    }

    #[test]
    fn windows_auth_default_off_round_trips_and_sends_no_credentials() {
        let old: SavedConnection = serde_json::from_str(
            r#"{"kind":"sqlserver","id":"a","name":"n","host":"h","port":1433,"user":"u"}"#,
        )
        .unwrap();
        assert!(!old.windows_auth);
        let o = old.options("pw".into());
        assert_eq!(
            (o.windows_auth, o.user.as_str(), o.password.as_str()),
            (false, "u", "pw")
        );
        assert_eq!(old.subtitle(), "u@h:1433");
        // Off is not written, so existing files stay as they are.
        assert!(!serde_json::to_string(&old).unwrap().contains("windows"));

        let mut c = old;
        c.windows_auth = true;
        let s = serde_json::to_string(&c).unwrap();
        assert!(s.contains(r#""windows_auth":true"#));
        let mut back: SavedConnection = serde_json::from_str(&s).unwrap();
        let o = back.options("pw".into());
        assert_eq!(
            (o.windows_auth, o.user.as_str(), o.password.as_str()),
            (true, "", "")
        );
        assert_eq!(back.subtitle(), "h:1433");

        // Another engine ignores the field.
        back.kind = DbKind::Mysql;
        let o = back.options("pw".into());
        assert_eq!(
            (o.windows_auth, o.user.as_str(), o.password.as_str()),
            (false, "u", "pw")
        );
    }

    #[test]
    fn windows_auth_stores_no_password() {
        let (mut c, _) = parse_url("sqlserver://sa@h/db").unwrap();
        let mut store = Store::Memory {
            passwords: Vec::new(),
            persist: false,
        };
        store.set_password(&c, Some("pw")).unwrap();
        assert!(store.has_password(&c.id));
        // Switching drops the password of the SQL Server login.
        c.windows_auth = true;
        store.set_password(&c, None).unwrap();
        assert!(!store.has_password(&c.id));
        store.set_password(&c, Some("pw")).unwrap();
        assert!(!store.has_password(&c.id));
    }

    #[test]
    fn windows_auth_from_a_url() {
        for q in [
            "trusted_connection=yes",
            "Integrated+Security=SSPI",
            "encrypt=true&integratedSecurity=true",
            "authenticator=winsspi",
        ] {
            for path in ["", "/app"] {
                let (c, _) = parse_url(&format!("sqlserver://db.corp:1434{path}?{q}")).unwrap();
                assert!(c.windows_auth, "{q}");
                assert_eq!((c.host.as_str(), c.port), ("db.corp", 1434));
            }
        }
        // A SQL Server login, also without a user, and other engines.
        for url in [
            "sqlserver://db.corp/app",
            "sqlserver://db.corp/app?trusted_connection=no",
            "sqlserver://sa:x@db.corp/app?trusted_connection=yes",
            "mysql://db.corp/app?trusted_connection=yes",
        ] {
            assert!(!parse_url(url).unwrap().0.windows_auth, "{url}");
        }
    }

    #[test]
    fn old_files_are_mysql_and_oracle_round_trips() {
        let old: Vec<SavedConnection> =
            serde_json::from_str(r#"[{"id":"a","name":"n","host":"h","port":3306,"user":"u"}]"#)
                .unwrap();
        assert_eq!(old[0].kind, DbKind::Mysql);
        let mut c = old[0].clone();
        c.kind = DbKind::Oracle;
        let s = serde_json::to_string(&c).unwrap();
        assert!(s.contains(r#""kind":"oracle""#));
        assert_eq!(
            serde_json::from_str::<SavedConnection>(&s).unwrap().kind,
            DbKind::Oracle
        );
    }
}

#[cfg(test)]
mod refuses_writes_tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn only_a_read_only_file_refuses_writes() {
        let mut lite = sqlite_connection(r"C:\data\app.db");
        assert!(!lite.refuses_writes());
        lite.read_only = true;
        assert!(lite.refuses_writes());

        // A locked Production server can be unlocked: it does not refuse writes for good.
        let (mut prod, _) = parse_url("mysql://u@db.example.com/app").unwrap();
        prod.env = Env::Prod;
        assert!(!prod.refuses_writes());
        // `read_only` only means something for a file; a server ignores it.
        prod.read_only = true;
        assert!(!prod.refuses_writes());
    }
}

#[cfg(test)]
mod share_tests {
    use super::*;
    use crate::connection::engine::specs;

    const NASTY: &str = "p@ss:w/r?d#1% &=+[x] ü密";

    fn server(kind: DbKind, host: &str, database: &str) -> SavedConnection {
        let mut c = sqlite_connection("x");
        c.kind = kind;
        c.tls = Tls::Required;
        c.host = host.into();
        c.port = kind.default_port();
        c.user = "us@r:/?#% é".into();
        c.database = Some(database.into());
        c
    }

    #[test]
    fn every_engine_and_tls_round_trips() {
        for spec in specs().iter().filter(|s| s.uses_host_port) {
            let database = if spec.kind == DbKind::Redis {
                "7"
            } else {
                "my db/?#%@ñ"
            };
            for host in ["db.example.com", "10.0.0.1", "::1", "fe80::1%eth0"] {
                for tls in [Tls::Required, Tls::Unverified, Tls::Disabled] {
                    let mut c = server(spec.kind, host, database);
                    c.tls = tls;
                    let url = to_url(&c, Some(NASTY));
                    let (got, password) = parse_url(&url).expect(&url);
                    assert_eq!(
                        (got.kind, got.host.as_str(), got.port, got.tls),
                        (spec.kind, host, spec.default_port, tls),
                        "{url}"
                    );
                    assert_eq!(got.user, c.user, "{url}");
                    assert_eq!(got.database, c.database, "{url}");
                    assert_eq!(password, NASTY, "{url}");
                    // Every TLS choice is stated, except where the bare scheme says it.
                    let bare = spec.kind == DbKind::Redis && tls == Tls::Disabled;
                    assert_eq!(url_tls(&url), (!bare).then_some(tls), "{url}");
                    assert!(url.contains(&format!(":{}", c.port)), "{url}");

                    let (got, password) = parse_url(&to_url(&c, None)).unwrap();
                    assert_eq!((got.user, password), (c.user.clone(), String::new()));
                }
            }
        }
    }

    #[test]
    fn what_is_written() {
        let mut c = server(DbKind::Postgres, "db", "app");
        c.user = "bob".into();
        assert_eq!(
            to_url(&c, Some("a b@c")),
            "postgresql://bob:a%20b%40c@db:5432/app?sslmode=verify-full"
        );
        assert_eq!(
            masked_url(&c),
            "postgresql://bob:••••••••@db:5432/app?sslmode=verify-full"
        );
        assert_eq!(
            to_url(&c, Some("")),
            "postgresql://bob@db:5432/app?sslmode=verify-full"
        );
        // Redis without a user, an IPv6 address typed with its brackets.
        let mut c = server(DbKind::Redis, "[::1]", "3");
        c.user = String::new();
        c.tls = Tls::Disabled;
        assert_eq!(to_url(&c, Some("pw")), "redis://:pw@[::1]:6379/3");
        assert_eq!(to_url(&c, None), "redis://[::1]:6379/3");
    }

    #[test]
    fn windows_sign_in_sends_no_user_or_password() {
        let mut c = server(DbKind::SqlServer, "db.corp", "app");
        c.windows_auth = true;
        let url = to_url(&c, Some("secret"));
        assert!(!url.contains("secret") && !url.contains('@'), "{url}");
        let (got, _) = parse_url(&url).unwrap();
        assert!(got.windows_auth && got.tls == Tls::Required, "{url}");
    }

    #[test]
    fn sqlite_paths_round_trip() {
        for (path, back) in [
            (r"C:\data\my #1 100%?.db", "C:/data/my #1 100%?.db"),
            (r"\\server\share\a.db", "//server/share/a.db"),
            ("/var/lib/données.db", "/var/lib/données.db"),
            ("rel/x.db", "rel/x.db"),
        ] {
            let url = to_url(&sqlite_connection(path), Some("no"));
            assert_eq!(
                parse_url(&url).unwrap().0.database.as_deref(),
                Some(back),
                "{url}"
            );
        }
    }

    #[test]
    fn urls_that_say_nothing_about_tls_read_as_before() {
        for url in [
            "mysql://u:p@h/d",
            "postgres://u@h/d?application_name=x",
            "postgres://u@h/d?sslmode=allow",
            "sqlserver://u@h/d",
            "oracle://u@h/s",
            "redis://h",
        ] {
            assert_eq!(url_tls(url), None, "{url}");
            assert_eq!(parse_url(url).unwrap().0.tls, Tls::Disabled, "{url}");
        }
        // Other tools' spellings; `require` is never read as less than verified.
        for (url, tls) in [
            ("postgres://u@h/d?sslmode=require", Tls::Required),
            ("mysql://u@h/d?sslMode=REQUIRED", Tls::Required),
            ("mssql://u@h/d?TrustServerCertificate=True", Tls::Unverified),
            ("mssql://u@h/d?encrypt=disable", Tls::Disabled),
            ("rediss://h", Tls::Required),
        ] {
            assert_eq!(parse_url(url).unwrap().0.tls, tls, "{url}");
        }
    }

    #[test]
    fn ipv6_and_stray_percent_signs() {
        let (c, _) = parse_url("mysql://u@[2001:db8::2]/d").unwrap();
        assert_eq!((c.host.as_str(), c.port), ("2001:db8::2", 3306));
        assert!(parse_url("mysql://u@[::1]x/d").is_none());
        let (_, password) = parse_url("mysql://u:%é%4@h/d").unwrap();
        assert_eq!(password, "%é%4");
        assert!(parse_url("sqlite:///%é.db").is_some());
    }
}
