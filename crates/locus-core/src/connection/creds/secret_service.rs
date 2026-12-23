//! The Secret Service (GNOME Keyring, KWallet) over D-Bus: one item per target in the user's
//! default collection. The desktop asks for the keyring's password only when an item that exists
//! has to be read or changed while it is locked; the call waits for the answer.

use futures_lite::future::block_on;
use oo7::dbus::{Collection, Error, Item, Service};

const LABEL: &str = "Locus";
const LOG: locus_log::Logger = locus_log::scoped!("creds");

/// What the Secret Service answered, or why it could not be reached. Never holds the secret.
#[derive(Debug, Clone)]
pub struct CredError(String);

impl From<Error> for CredError {
    fn from(e: Error) -> Self {
        CredError(e.to_string())
    }
}

impl std::fmt::Display for CredError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn attributes(target: &str) -> Vec<(&'static str, &str)> {
    vec![("application", "locus"), ("target", target)]
}

/// The default collection. `None` on a system without a Secret Service, or before anything was
/// saved in it: nothing is found then, and connections that need no password still work.
async fn existing() -> Result<Option<Collection>, CredError> {
    match Service::new().await {
        Ok(s) => Ok(s.with_alias(Service::DEFAULT_COLLECTION).await?),
        Err(e) => {
            locus_log::warn!(LOG => "no Secret Service err={e}");
            Ok(None)
        }
    }
}

/// The items saved for `target`. Finding them needs no unlocked keyring.
async fn items(target: &str) -> Result<Vec<Item>, CredError> {
    match existing().await? {
        Some(c) => Ok(c.search_items(&attributes(target)).await?),
        None => Ok(Vec::new()),
    }
}

pub fn write_target(target: &str, user: &str, secret: &str) -> Result<(), CredError> {
    let label = format!("{LABEL}: {user}");
    block_on(async {
        // Creates the collection when there is none.
        let c = Service::new().await?.default_collection().await?;
        c.unlock(None).await?;
        // `true`: replaces the item with the same attributes.
        c.create_item(&label, &attributes(target), secret, true, None)
            .await?;
        Ok(())
    })
}

pub fn read_target(target: &str) -> Result<Option<String>, CredError> {
    block_on(async {
        let items = items(target).await?;
        let Some(item) = items.first() else {
            return Ok(None);
        };
        item.unlock(None).await?;
        let secret = item.secret().await?;
        Ok(Some(String::from_utf8_lossy(&secret).into_owned()))
    })
}

pub fn delete_target(target: &str) -> Result<(), CredError> {
    block_on(async {
        for item in items(target).await? {
            item.unlock(None).await?;
            item.delete(None).await?;
        }
        Ok(())
    })
}
