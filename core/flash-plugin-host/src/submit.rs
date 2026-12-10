//! Helper functions for plugin views capabilities advertised in `start`, plus `submit` and
//! `suggest` wire formatting.

use crate::api::InstalledKind;

/// View names advertised in `start.params.views`.
#[must_use]
pub fn advertised_views(views_enabled: bool, menu_bar_enabled: bool) -> Vec<String> {
    let mut views = Vec::new();
    if views_enabled {
        views.extend(
            [
                "grid",
                "agenda",
                "list",
                "dashboard",
                "detail",
                "reading",
                "form",
            ]
            .into_iter()
            .map(str::to_owned),
        );
    }
    if menu_bar_enabled {
        views.push("menuBar".to_owned());
    }
    views
}

/// Action kinds advertised in `start.params.actions` for a plugin of `kind`.
#[must_use]
pub fn advertised_actions(kind: InstalledKind, views_enabled: bool) -> Vec<String> {
    let mut actions: Vec<&str> = match kind {
        InstalledKind::Local => vec![
            "openUrl",
            "openFile",
            "revealFile",
            "copyImage",
            "copyFile",
            "copyText",
            "pasteText",
            "setQuery",
            "run",
            "openSettings",
        ],
        InstalledKind::Box => vec![
            "openUrl",
            "revealFile",
            "copyImage",
            "copyFile",
            "copyText",
            "pasteText",
            "setQuery",
            "run",
            "openSettings",
        ],
    };
    if views_enabled {
        actions.push("push");
        actions.push("saveFile");
    }
    actions.into_iter().map(str::to_owned).collect()
}
