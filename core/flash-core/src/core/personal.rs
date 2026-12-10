//! Core entry point and builders for personal Apple data plugins (`Scope::Contacts`,
//! `Scope::Reminders`, `Scope::ReminderAdd`, `Scope::AppNotes`, and `Scope::AppNoteCreate`).

use std::sync::Arc;

use super::start::RuntimeParts;
use super::{Core, CoreConfig, db_dir};
use crate::abi::Scope;
use crate::clock::CoreClock;
use crate::devtools::random::RandomStream;
use crate::error::Error;
use crate::notes::{
    FlashNote, FlashNotesPlugin, FlashTask, FlashTasksPlugin, NoteSaveInput, NotesService,
    TaskSaveInput, notes_block, tasks_block,
};
use crate::plugin::Plugin;
use crate::plugins::commands::CommandsPlugin;
use crate::plugins::personal::app_notes::{
    APP_NOTES_SCHEMA, AppNoteFeedInput, AppNotesPlugin, AppNotesTailPlugin,
};
use crate::plugins::personal::contacts::{CONTACTS_SCHEMA, ContactInput, ContactsPlugin};
use crate::plugins::personal::reminders::{
    REMINDERS_SCHEMA, ReminderFeedInput, RemindersPlugin, RemindersTailPlugin,
};
use crate::results::AlignedBytes;
use crate::settings::SettingsSnapshot;

/// Which Apple Notes / `OneNote` capabilities are active at startup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum AppNotesMode {
    #[default]
    Off,
    SearchOnly,
    SearchAndCreate,
}

/// Feature flags gating personal Apple/OS data plugins and their scopes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PersonalFlags {
    pub(crate) contacts: bool,
    pub(crate) reminders: bool,
    pub(crate) app_notes: AppNotesMode,
    pub(crate) notes: bool,
}

impl PersonalFlags {
    pub(crate) const fn from_config(config: &CoreConfig) -> Self {
        let app_notes = match (config.app_notes, config.app_note_create) {
            (false, _) => AppNotesMode::Off,
            (true, false) => AppNotesMode::SearchOnly,
            (true, true) => AppNotesMode::SearchAndCreate,
        };
        Self {
            contacts: config.contacts,
            reminders: config.reminders,
            app_notes,
            notes: config.notes,
        }
    }
}

/// Built-in personal data plugins bundled so `Core` and `start.rs` hold one handle.
#[derive(Default)]
pub(crate) struct PersonalBuiltins {
    pub(crate) contacts: Option<Arc<ContactsPlugin>>,
    pub(crate) reminders: Option<Arc<RemindersPlugin>>,
    pub(crate) reminders_tail: Option<Arc<RemindersTailPlugin>>,
    pub(crate) app_notes: Option<Arc<AppNotesPlugin>>,
    pub(crate) app_notes_tail: Option<Arc<AppNotesTailPlugin>>,
    pub(crate) notes: Option<Arc<NotesService>>,
    pub(crate) flash_notes: Option<Arc<FlashNotesPlugin>>,
    pub(crate) flash_tasks: Option<Arc<FlashTasksPlugin>>,
}

impl PersonalBuiltins {
    pub(crate) fn apply_settings(&self, snapshot: &SettingsSnapshot) {
        if let (Some(contacts), Some(values)) =
            (&self.contacts, snapshot.section(CONTACTS_SCHEMA.section))
        {
            contacts.apply_settings(values);
        }
        if let (Some(reminders), Some(values)) =
            (&self.reminders, snapshot.section(REMINDERS_SCHEMA.section))
        {
            reminders.apply_settings(values);
        }
        if let (Some(app_notes), Some(values)) =
            (&self.app_notes, snapshot.section(APP_NOTES_SCHEMA.section))
        {
            app_notes.apply_settings(values);
        }
    }

    pub(super) fn push_plugins(&self, out: &mut Vec<Arc<dyn Plugin>>) {
        if let Some(contacts) = &self.contacts {
            out.push(Arc::clone(contacts) as Arc<dyn Plugin>);
        }
        if let Some(reminders) = &self.reminders {
            out.push(Arc::clone(reminders) as Arc<dyn Plugin>);
        }
        if let Some(tail) = &self.reminders_tail {
            out.push(Arc::clone(tail) as Arc<dyn Plugin>);
        }
        if let Some(app_notes) = &self.app_notes {
            out.push(Arc::clone(app_notes) as Arc<dyn Plugin>);
        }
        if let Some(tail) = &self.app_notes_tail {
            out.push(Arc::clone(tail) as Arc<dyn Plugin>);
        }
        if let Some(flash_notes) = &self.flash_notes {
            out.push(Arc::clone(flash_notes) as Arc<dyn Plugin>);
        }
        if let Some(flash_tasks) = &self.flash_tasks {
            out.push(Arc::clone(flash_tasks) as Arc<dyn Plugin>);
        }
    }

    pub(super) fn clear_on_leave(&self, scope: Scope) {
        if scope == Scope::Contacts
            && let Some(contacts) = &self.contacts
        {
            contacts.clear_view();
        }
        if matches!(scope, Scope::Reminders | Scope::ReminderAdd)
            && let Some(reminders) = &self.reminders
        {
            reminders.clear_view();
        }
        if matches!(scope, Scope::AppNotes | Scope::AppNoteCreate)
            && let Some(app_notes) = &self.app_notes
        {
            app_notes.clear_view();
        }
    }

    pub(super) fn clear_on_enter(&self, entering: Scope) {
        if entering != Scope::Contacts
            && let Some(contacts) = &self.contacts
        {
            contacts.clear_view();
        }
        if let Some(reminders) = &self.reminders {
            if entering == Scope::ReminderAdd {
                reminders.clear_records_only();
            } else if entering != Scope::Reminders {
                reminders.clear_view();
            }
        }
        if let Some(app_notes) = &self.app_notes {
            if entering == Scope::AppNoteCreate {
                app_notes.clear_records_only();
            } else if entering != Scope::AppNotes {
                app_notes.clear_view();
            }
        }
    }
}

pub(super) fn build_personal_plugins(
    config: &CoreConfig,
    runtime: &RuntimeParts,
    commands: &Arc<CommandsPlugin>,
    clock: &Arc<CoreClock>,
    random: Option<Arc<RandomStream>>,
) -> PersonalBuiltins {
    let contacts = Arc::new(ContactsPlugin::new(
        Arc::clone(&runtime.search),
        config.contacts,
    ));
    contacts.attach_commands(Arc::clone(commands));
    let reminders = Arc::new(RemindersPlugin::new(
        Arc::clone(&runtime.search),
        config.reminders,
    ));
    reminders.attach_commands(Arc::clone(commands));
    let reminders_tail = Arc::new(reminders.tail_plugin());
    let app_notes = Arc::new(AppNotesPlugin::new(
        Arc::clone(&runtime.search),
        config.app_notes,
    ));
    app_notes.attach_commands(Arc::clone(commands));
    let app_notes_tail = Arc::new(app_notes.tail_plugin(config.app_note_create));
    let notes = config.notes.then(|| {
        Arc::new(NotesService::new(
            db_dir(&config.data_dir),
            None,
            Arc::clone(clock),
            random,
            Arc::clone(&runtime.search),
        ))
    });
    let flash_notes = Some(Arc::new(FlashNotesPlugin::new(notes.clone())));
    let flash_tasks = Some(Arc::new(FlashTasksPlugin::new(notes.clone())));
    PersonalBuiltins {
        contacts: Some(contacts),
        reminders: Some(reminders),
        reminders_tail: Some(reminders_tail),
        app_notes: Some(app_notes),
        app_notes_tail: Some(app_notes_tail),
        notes,
        flash_notes,
        flash_tasks,
    }
}

impl Core {
    /// Replaces the RAM-only contacts feed; an empty slice drops all entries and posts
    /// `ResultsStale` when the feed changed from non-empty.
    pub fn set_contacts(&self, records: &[ContactInput<'_>]) -> Result<(), Error> {
        let plugin = self.builtin(self.personal.contacts.as_ref(), "contacts")?;
        plugin.set(records)
    }

    /// Replaces the RAM-only reminders feed and active default list name; empty `records` drop all
    /// reminder entries and post `ResultsStale` when the view changed.
    pub fn set_reminders(&self, feed: &ReminderFeedInput<'_>) -> Result<(), Error> {
        let plugin = self.builtin(self.personal.reminders.as_ref(), "reminders")?;
        plugin.set(feed)
    }

    /// Replaces the RAM-only OS notes feed and active default folder name; empty `records` drop all
    /// cached note rows and post `ResultsStale` when the view changed.
    pub fn set_app_notes(&self, feed: &AppNoteFeedInput<'_>) -> Result<(), Error> {
        let plugin = self.builtin(self.personal.app_notes.as_ref(), "app_notes")?;
        plugin.set(feed)
    }

    /// Lists all live first-party Markdown notes (pinned first, then newest updated).
    pub fn notes_list(&self) -> Result<Vec<FlashNote>, Error> {
        let svc = self.builtin(self.personal.notes.as_ref(), "notes")?;
        svc.list_notes()
    }

    /// Serializes all live first-party Markdown notes as a `ListKind::FlashNotes` block.
    pub fn notes_list_block(&self) -> Result<AlignedBytes, Error> {
        notes_block(&self.notes_list()?)
    }

    /// Creates or updates a first-party Markdown note and returns the saved note.
    pub fn notes_save(&self, input: NoteSaveInput<'_>) -> Result<FlashNote, Error> {
        let svc = self.builtin(self.personal.notes.as_ref(), "notes")?;
        svc.save_note(input)
    }

    /// Soft-deletes a first-party Markdown note.
    pub fn notes_delete(&self, id: &str) -> Result<(), Error> {
        let svc = self.builtin(self.personal.notes.as_ref(), "notes")?;
        svc.delete_note(id)
    }

    /// Exports one live first-party note as YAML frontmatter + Markdown text.
    pub fn notes_export_md(&self, id: &str) -> Result<String, Error> {
        let svc = self.builtin(self.personal.notes.as_ref(), "notes")?;
        svc.export_note_md(id)
    }

    /// Lists live first-party tasks (active only when `include_completed` is false).
    pub fn tasks_list(&self, include_completed: bool) -> Result<Vec<FlashTask>, Error> {
        let svc = self.builtin(self.personal.notes.as_ref(), "tasks")?;
        svc.list_tasks(include_completed)
    }

    /// Serializes live first-party tasks as a `ListKind::FlashTasks` block.
    pub fn tasks_list_block(&self, include_completed: bool) -> Result<AlignedBytes, Error> {
        tasks_block(&self.tasks_list(include_completed)?)
    }

    /// Creates or updates a first-party task and returns the saved task.
    pub fn tasks_save(&self, input: TaskSaveInput<'_>) -> Result<FlashTask, Error> {
        let svc = self.builtin(self.personal.notes.as_ref(), "tasks")?;
        svc.save_task(input)
    }

    /// Toggles completion of a first-party task and returns its new completion state.
    pub fn tasks_toggle(&self, id: &str) -> Result<bool, Error> {
        let svc = self.builtin(self.personal.notes.as_ref(), "tasks")?;
        svc.toggle_task(id)
    }

    /// Soft-deletes a first-party task.
    pub fn tasks_delete(&self, id: &str) -> Result<(), Error> {
        let svc = self.builtin(self.personal.notes.as_ref(), "tasks")?;
        svc.delete_task(id)
    }
}
