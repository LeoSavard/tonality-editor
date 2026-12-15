// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Who is asking (docs/MODULES.md, "Who is asking"). The core is one person, `LOCAL`, and has no sign-in. With
//! the `immich` module a request is signed in, and the module's layer runs the request's handler as that person
//! (`run_as`), so no handler takes a user: the records each person has — recent photos, settings, presets — are
//! keyed by `id()`, and which photos a person may open is the module's to say (`may_open`, `admitted`).

use std::future::Future;

use crate::App;

/// The one person of a build without sign-in.
pub const LOCAL: &str = "local";

/// A signed-in person (module `immich`).
#[derive(Clone, Debug)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub email: String,
    /// Their Immich API key, for Immich calls made for them.
    pub api_key: String,
    /// Their folder's name in Immich's internal library, when they have a storage label.
    pub storage_label: Option<String>,
    /// An Immich administrator: who may change this server's own settings (`administers`).
    pub admin: bool,
}

tokio::task_local! {
    static PERSON: Person;
}

/// The id records are kept under for whoever is asking: `LOCAL` without sign-in.
pub fn id() -> String {
    PERSON
        .try_with(|p| p.id.clone())
        .unwrap_or_else(|_| LOCAL.to_string())
}

/// The signed-in person, when there is sign-in.
pub fn current() -> Option<Person> {
    PERSON.try_with(Clone::clone).ok()
}

/// Whether whoever is asking may change this server's own settings, those of no one person (the phone footage's
/// allowance): an Immich administrator, or anyone where there is no sign-in.
pub fn administers(app: &App) -> bool {
    #[cfg(feature = "immich")]
    if app.signin.is_some() {
        return current().is_some_and(|p| p.admin);
    }
    let _ = app;
    true
}

/// Run `f` as `p`.
pub async fn run_as<F: Future>(p: Person, f: F) -> F::Output {
    PERSON.scope(p, f).await
}

/// `tokio::spawn`, still as whoever is asking: a background task (an export) acts for the person who started it.
pub fn spawn<F>(f: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match current() {
        Some(p) => tokio::spawn(run_as(p, f)),
        None => tokio::spawn(f),
    }
}

/// Whether whoever is asking may open photo `key`: always, without sign-in.
pub(crate) async fn may_open(app: &App, key: &str) -> bool {
    #[cfg(feature = "immich")]
    if let Some(p) = current() {
        return crate::signin::may_open(app, &p, key).await;
    }
    let _ = (app, key);
    true
}

/// Photo `key` was opened by whoever is asking, who may open it from now on.
pub(crate) async fn admitted(app: &App, key: &str) {
    #[cfg(feature = "immich")]
    if let Some(p) = current() {
        crate::signin::admitted(app, &p, key).await;
    }
    let _ = (app, key);
}

/// The part of `root` whoever is asking may browse, and open photos in by path: all of it without sign-in; with
/// it, the module's to say (`signin::browsable_folder`). `None`: the folder is not theirs to browse.
pub(crate) fn folder(root: &crate::config::Root) -> Option<std::path::PathBuf> {
    #[cfg(feature = "immich")]
    if let Some(p) = current() {
        return crate::signin::browsable_folder(root, &p);
    }
    Some(root.mount.clone())
}

/// Whether whoever is asking may open a photo by its path (`/open?path=…`): always without sign-in; with it, only
/// where the configuration allows it (`[server] allow_path_open`).
pub(crate) fn may_open_paths(app: &App) -> bool {
    #[cfg(feature = "immich")]
    if current().is_some() {
        return app.config.server.allow_path_open;
    }
    let _ = app;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_core_is_one_person_and_sign_in_makes_another() {
        assert_eq!(id(), LOCAL);
        assert!(current().is_none());
        let p = Person {
            id: "u1".into(),
            name: "A".into(),
            email: String::new(),
            api_key: "k".into(),
            storage_label: None,
            admin: false,
        };
        assert_eq!(run_as(p, async { id() }).await, "u1");
        assert_eq!(id(), LOCAL);
    }
}
