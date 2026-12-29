//! Settings › Spaces / Connections actions (`ManageEvent`): open the existing editors,
//! import connections from a `.env` file, export the connections (no passwords) to JSON.
use crate::settings::page::ManageEvent;
use crate::shell::*;
use locus_core::connection::dbeaver::Imported;
use locus_core::connection::store::{SavedConnection, new_id, parse_url};

const LOG: locus_log::Logger = locus_log::scoped!("conn");

impl Locus {
    pub(crate) fn on_manage_event(
        &mut self,
        ev: &ManageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Spaces and connections are managed in the main window.
        if self.page_window {
            let ev = ev.clone();
            return self.in_main(None, cx, move |m, window, cx| {
                m.on_manage_event(&ev, window, cx)
            });
        }
        match ev {
            ManageEvent::EditSpace(id) => {
                if let Some(i) = self.spaces.iter().position(|s| &s.id == id) {
                    let at = window.mouse_position();
                    self.open_space_popover(i, at, window, cx);
                }
            }
            ManageEvent::NewSpace => self.new_space(window, cx),
            ManageEvent::NewConnection => self.open_form(None, window, cx),
            ManageEvent::EditConnection(id) => {
                if let Some(c) = self.conns.iter().find(|c| &c.id == id).cloned() {
                    self.open_form(Some(c), window, cx);
                }
            }
            ManageEvent::ImportDbeaver => self.import_dbeaver(window, cx),
            ManageEvent::ImportEnv => self.import_env(window, cx),
            ManageEvent::ExportConnections => self.export_conns(window, cx),
        }
    }

    /// Asks for a `.env` file and adds every connection URL found in it.
    fn import_env(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = crate::shell::file_dialog::open(
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            },
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = rx.await else {
                return;
            };
            let Some(p) = paths.into_iter().next() else {
                return;
            };
            let read = cx
                .background_executor()
                .spawn(async move { std::fs::read_to_string(&p) })
                .await;
            let _ = this.update(cx, |this, cx| match read {
                Ok(text) => {
                    let found = env_connections(&text);
                    if found.is_empty() {
                        crate::shell::toast::show(t!("sp.m_env_none").to_string(), cx);
                        return;
                    }
                    let Some((added, same)) = this.add_imported(found, cx) else {
                        return;
                    };
                    locus_log::info!(LOG => "env import added={} same={}", added.len(), same);
                    let mut msg =
                        vec![t!("sp.m_env_done", count = added.len().to_string()).into_owned()];
                    if same > 0 {
                        msg.push(t!("conn.dbeaver_same", count = same.to_string()).into_owned());
                    }
                    crate::shell::toast::show(msg.join(" "), cx);
                    cx.notify();
                }
                Err(e) => crate::shell::toast::show(
                    t!("sp.m_env_failed", msg = e.to_string()).to_string(),
                    cx,
                ),
            });
        })
        .detach();
    }

    /// Saves the connections, without passwords, as JSON where the user chooses.
    fn export_conns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let json = match export_json(&self.conns) {
            Ok(j) => j,
            Err(e) => {
                crate::shell::toast::show(
                    t!("sp.m_export_failed", msg = e.to_string()).to_string(),
                    cx,
                );
                return;
            }
        };
        let dir = locus_paths::documents_dir();
        let rx = crate::shell::file_dialog::save(&dir, "locus-connections.json", cx);
        cx.spawn_in(window, async move |_, cx| {
            let Some(path) = rx.await else { return };
            let r = cx
                .background_executor()
                .spawn(async move { std::fs::write(&path, json) })
                .await;
            let _ = cx.update(|_, cx| match r {
                Ok(()) => crate::shell::toast::show(t!("sp.m_exported").to_string(), cx),
                Err(e) => crate::shell::toast::show(
                    t!("sp.m_export_failed", msg = e.to_string()).to_string(),
                    cx,
                ),
            });
        })
        .detach();
    }
}

/// The connections as JSON. `SavedConnection` has no password field and skips the SSH
/// secret, so nothing secret is written.
fn export_json(conns: &[SavedConnection]) -> serde_json::Result<String> {
    serde_json::to_string_pretty(conns)
}

/// Connection URLs in a `.env` file (`KEY=url`, optional `export`, quotes, comments),
/// each with a fresh id and a name from its database or host.
fn env_connections(text: &str) -> Vec<Imported> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let val = val.trim().trim_matches(|c| c == '"' || c == '\'');
        let Some((mut c, pass)) = parse_url(val) else {
            continue;
        };
        c.id = new_id();
        if c.name == "bench" || c.name.is_empty() {
            c.name = c
                .database
                .clone()
                .filter(|d| !d.is_empty())
                .map(|d| format!("{d} @ {}", c.host))
                .unwrap_or_else(|| key.trim().to_string());
        }
        out.push(Imported {
            conn: c,
            password: (!pass.is_empty()).then_some(pass),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn env_file_urls_become_connections() {
        let text = "# db\nexport DATABASE_URL=\"postgres://me:pw@db.local:5433/app\"\nPORT=3000\nREDIS='redis://cache:6379/2'\n";
        let v = env_connections(text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].conn.host, "db.local");
        assert_eq!(v[0].conn.port, 5433);
        assert_eq!(v[0].conn.name, "app @ db.local");
        assert_eq!(v[0].password.as_deref(), Some("pw"));
        assert_ne!(v[0].conn.id, v[1].conn.id);
    }

    /// The chosen icon travels with the export; a cleared one is not written.
    #[::core::prelude::v1::test]
    fn export_keeps_the_chosen_icon() {
        let (mut c, _) = parse_url("mysql://u@h:3306/d").unwrap();
        assert!(!export_json(&[c.clone()]).unwrap().contains("\"icon\""));
        c.icon = Some("star".into());
        let j = export_json(&[c]).unwrap();
        let back: Vec<SavedConnection> = serde_json::from_str(&j).unwrap();
        assert_eq!(back[0].icon.as_deref(), Some("star"));
    }

    #[::core::prelude::v1::test]
    fn export_has_no_password() {
        let (c, _) = parse_url("mysql://u:secret@h:3306/d").unwrap();
        let j = export_json(&[c]).unwrap();
        assert!(!j.contains("secret"));
        assert!(j.contains("\"host\": \"h\""));
    }
}
