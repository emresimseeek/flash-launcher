//! Built-in `load_skill` tool lazily loading a discovered `SKILL.md` body.

use serde_json::Value;

use crate::runtime::{ToolExecutionContext, ToolOutput};
use crate::skills::load_skill_body;

/// Executes `load_skill(id)`.
pub(crate) fn exec_load_skill(ctx: &ToolExecutionContext<'_>, args: &Value) -> ToolOutput {
    let Some(requested) = args.get("id").and_then(Value::as_str).map(str::trim) else {
        return ToolOutput::err("missing required string argument `id`".to_owned());
    };
    if requested.is_empty() {
        return ToolOutput::err("`id` must not be empty".to_owned());
    }

    let wanted = requested.to_ascii_lowercase();
    let Some(summary) = ctx.skills.iter().find(|s| {
        s.id.eq_ignore_ascii_case(&wanted)
            || s.name.eq_ignore_ascii_case(&wanted)
            || s.triggers.iter().any(|t| t.eq_ignore_ascii_case(&wanted))
    }) else {
        return ToolOutput::err(format!("unknown skill `{requested}`"));
    };

    match load_skill_body(summary) {
        Ok(doc) => {
            let mut out = format!(
                "# Skill: {} (`{}`)\n\n{}",
                doc.summary.name, doc.summary.id, doc.body
            );
            if doc.truncated {
                out.push_str("\n\n... (skill body truncated to 32 KiB)");
            }
            ToolOutput::ok(out)
        }
        Err(err) => ToolOutput::err(format!("failed loading skill: {err}")),
    }
}
