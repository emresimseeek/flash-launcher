//! One-line summaries of `permissions.system` and `permissions.data` entries for the plugin
//! install dialog and the store detail.

use flash_plugin_protocol::manifest::{DataPermission, SystemPermission};

use super::review::DetectedFolderKind;

/// What `perm` lets a plugin of `kind` do, in the words the install dialog shows.
pub(crate) fn system_permission_summary(
    perm: SystemPermission,
    kind: DetectedFolderKind,
) -> &'static str {
    match perm {
        // The host refuses `apps.openWith` to sandboxed plugins, so promising it would overstate
        // what the user grants.
        SystemPermission::Apps if kind == DetectedFolderKind::Box => "List installed apps",
        SystemPermission::Apps => "List installed apps and open items in an app",
        SystemPermission::FileIndex => "Search indexed file names and paths (metadata only)",
        SystemPermission::Clipboard => "Read your clipboard history and copied images",
        SystemPermission::FrontApp => "See the frontmost application",
        SystemPermission::FrontTab => "See the active browser tab",
        SystemPermission::FileSelection if cfg!(target_os = "linux") => {
            "Read files selected in the file manager"
        }
        SystemPermission::FileSelection => "Read files selected in Finder / File Explorer",
        SystemPermission::Browsers => "Read open browser tabs and bookmarks",
        SystemPermission::Windows => "List open desktop windows",
        SystemPermission::WindowsWrite => "Move, resize, and focus desktop windows",
        SystemPermission::Audio => "List audio input and output devices",
        SystemPermission::AudioWrite => "Switch default audio devices",
        SystemPermission::NowPlaying => "See currently playing media",
        SystemPermission::NowPlayingWrite => "Control media playback",
        SystemPermission::FilePicker => "Ask you to pick files from disk",
        SystemPermission::Trash => "Move selected or picked files to Trash",
        SystemPermission::Notify => "Show desktop notifications",
    }
}

/// What `perm` lets a plugin do with the user's Flash data, in the words the install dialog shows.
pub(crate) fn data_permission_summary(perm: DataPermission) -> &'static str {
    match perm {
        DataPermission::NotesRead => "Read your Flash notes",
        DataPermission::NotesWrite => "Create, edit, and delete your Flash notes",
        DataPermission::TasksRead => "Read your Flash tasks",
        DataPermission::TasksWrite => "Create, edit, toggle, and delete your Flash tasks",
        DataPermission::QuicklinksRead => "Read your Flash quicklinks",
        DataPermission::QuicklinksWrite => "Create, edit, and remove your Flash quicklinks",
        DataPermission::SnippetsRead => "Read your Flash text snippets",
        DataPermission::SnippetsCreate => "Create new Flash text snippets",
        DataPermission::TimersRead => "See active Flash timers and pomodoro",
        DataPermission::TimersWrite => "Start, pause, resume, and stop Flash timers",
        DataPermission::CalendarRead => "Read your connected calendar events",
        DataPermission::CalendarWrite => "Create events in your connected calendars",
        DataPermission::RemindersRead => "Read your OS reminders",
        DataPermission::RemindersWrite => "Create OS reminders",
        DataPermission::ContactsRead => "Search your OS contacts",
        DataPermission::ProjectsRead => "Read recent editor projects",
        DataPermission::GitReposRead => "List discovered local Git repositories",
        DataPermission::Util => "Use Flash QR, rates, calculator, translate, and dictionary tools",
        DataPermission::CommandsLaunch => "Launch commands in other plugins or Flash",
    }
}

#[cfg(test)]
mod tests {
    use super::{DetectedFolderKind, SystemPermission, system_permission_summary};

    #[test]
    fn box_apps_summary_leaves_out_opening_items() {
        assert_eq!(
            system_permission_summary(SystemPermission::Apps, DetectedFolderKind::Box),
            "List installed apps"
        );
    }

    #[test]
    fn local_apps_summary_still_names_opening_items() {
        assert_eq!(
            system_permission_summary(SystemPermission::Apps, DetectedFolderKind::Local),
            "List installed apps and open items in an app"
        );
    }
}
