//! Filesystem and config-file scenario ops.

use super::super::format::{self, Expect, Match, Step, Text};
use super::checks::eq;
use super::{Bound, Out, Player, WAIT, write_atomic};

fn text_utf8(t: Option<&Text>) -> Result<String, String> {
    match t {
        Some(Text::Utf8(s)) => Ok(s.clone()),
        Some(Text::Hex(_) | Text::Repeat(_)) => {
            Err("paths on disk are plain UTF-8 strings (APFS)".into())
        }
        None => Err("missing path".into()),
    }
}

impl Player<'_> {
    pub(super) fn op_write_file(&self, step: &Step, rep: Option<u32>) -> Out {
        let p = self.path(&text_utf8(step.path.as_ref())?)?;
        let bytes = match (&step.text, &step.hex) {
            (Some(t), None) => self.bytes(t, rep)?,
            (None, Some(h)) => format::hex(h)?,
            _ => return Err("write_file needs text or hex".into()),
        };
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        write_atomic(&p, &bytes)
    }

    pub(super) fn op_mkdir(&self, step: &Step) -> Out {
        let p = self.path(&text_utf8(step.path.as_ref())?)?;
        std::fs::create_dir_all(p).map_err(|e| e.to_string())
    }

    pub(super) fn op_remove_path(&self, step: &Step) -> Out {
        let p = self.path(&text_utf8(step.path.as_ref())?)?;
        if p.is_dir() {
            std::fs::remove_dir_all(&p).map_err(|e| e.to_string())
        } else {
            std::fs::remove_file(&p).map_err(|e| e.to_string())
        }
    }

    pub(super) fn op_rename_path(&self, step: &Step) -> Out {
        let from = self.path(step.from.as_deref().ok_or("rename_path needs from")?)?;
        let to = self.path(step.to.as_deref().ok_or("rename_path needs to")?)?;
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::rename(from, to).map_err(|e| e.to_string())
    }

    pub(super) fn op_write_config(&self, step: &Step, rep: Option<u32>) -> Out {
        let toml = String::from_utf8(self.toml_field(&step.toml, "toml", rep)?)
            .map_err(|_| "write_config toml must be UTF-8; use write_file hex")?;
        self.write_config(&toml)
    }

    pub(super) fn op_config_settle(&mut self, step: &Step, label: usize, rep: Option<u32>) -> Out {
        let toml = String::from_utf8(self.toml_field(&step.toml, "toml", rep)?)
            .map_err(|_| "config_settle toml must be UTF-8")?;
        self.write_config(&toml)?;
        let section = step.section.clone().ok_or("config_settle needs section")?;
        let m = Match {
            section: Some(section),
            ..Match::default()
        };
        self.wait_event(label, "settings_changed", Some(&m), WAIT)?;
        Ok(())
    }

    pub(super) fn op_config_file(&mut self, step: &Step, e: &Expect, label: usize) -> Out {
        let text = std::fs::read_to_string(self.data_dirs[label].join("config.toml"))
            .map_err(|err| err.to_string())?;
        for l in e.lines.iter().flatten() {
            if !text.lines().any(|x| x.trim() == l) {
                return Err(format!("config.toml has no line {l:?}:\n{text}"));
            }
        }
        for l in e.no_lines.iter().flatten() {
            if text.lines().any(|x| x.trim() == l) {
                return Err(format!("config.toml still has the line {l:?}"));
            }
        }
        for lc in e.line_count.iter().flatten() {
            let n = text
                .lines()
                .filter(|x| x.trim_start().starts_with(&lc.prefix))
                .count();
            eq(
                &format!("lines starting {:?}", lc.prefix),
                &n,
                &(lc.count as usize),
            )?;
        }
        if let Some(name) = &e.same_as {
            match self.bound.get(name) {
                Some(Bound::Text(t)) => eq("config.toml bytes", &text, t)?,
                other => return Err(format!("{name:?} is not a bound file text: {other:?}")),
            }
        }
        self.bind(step, Bound::Text(text));
        Ok(())
    }
}
