//! Linux package details loader (`pacman -Qi` / `-Si`) displayed inside the launcher `PageView`.
//! Uses strict package-name validation, bounded output/timeout, and never invokes a shell.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use flash_core::plugins::packages::linux::{
    PACMAN_INFO_CAP, find_aur_helper, find_pacman, is_valid_pacman_name, parse_pacman_info,
};
use flash_pages::markdown::compile_markdown;
use flash_pages::model::{DocBuilder, Document};

const INFO_TIMEOUT: Duration = Duration::from_secs(6);

/// Loads package details for `name` using `pacman -Qi` (falling back to `-Si`, then AUR helper).
pub fn fetch_package_details(name: &str) -> Result<Document, String> {
    if !is_valid_pacman_name(name) {
        return Err("Invalid package name.".to_owned());
    }
    let pacman = find_pacman().ok_or_else(|| "pacman not found.".to_owned())?;
    let mut output = run_bounded(&pacman, &["-Qi", "--", name]).ok();
    let mut source = "Installed (pacman)";
    if output.is_none() {
        output = run_bounded(&pacman, &["-Si", "--", name]).ok();
        source = "Repository (pacman)";
    }
    if output.is_none()
        && let Some((helper, helper_bin)) = find_aur_helper()
    {
        output = run_bounded(&helper_bin, &["-Si", "--", name]).ok();
        source = match helper {
            flash_core::plugins::packages::linux::AurHelper::Paru => "AUR / Sync (paru)",
            flash_core::plugins::packages::linux::AurHelper::Yay => "AUR / Sync (yay)",
        };
    }
    let bytes = output.ok_or_else(|| format!("No package details found for {name}."))?;
    let fields = parse_pacman_info(&bytes);
    if fields.is_empty() {
        return Err(format!("Could not parse details for {name}."));
    }
    Ok(build_details_page(name, source, &fields))
}

fn build_details_page(name: &str, source: &str, fields: &[(String, String)]) -> Document {
    let mut description = String::new();
    let mut table_md = String::from("| Field | Value |\n| --- | --- |\n");
    let mut meta_pairs: Vec<(String, String)> = vec![("Source".to_owned(), source.to_owned())];
    for (k, v) in fields {
        if k.eq_ignore_ascii_case("Description") {
            description = v.clone();
        } else if matches!(
            k.as_str(),
            "Version"
                | "Repository"
                | "URL"
                | "Installed Size"
                | "Download Size"
                | "Licenses"
                | "Install Date"
                | "Install Reason"
                | "Packager"
        ) {
            meta_pairs.push((k.clone(), v.clone()));
        }
        let safe_v = v.replace('|', "\\|");
        table_md.push_str(&format!("| {k} | {safe_v} |\n"));
    }
    let mut md = String::new();
    if !description.is_empty() {
        md.push_str(&description);
        md.push_str("\n\n");
    }
    md.push_str(&table_md);
    let mut doc = compile_markdown(&md, Some(name), &[], false, false);
    let mut meta_builder = DocBuilder::new();
    for (k, v) in &meta_pairs {
        meta_builder.push_meta(k, v, None);
    }
    doc.runs.extend(meta_builder.finish().runs);
    doc
}

fn run_bounded(program: &std::path::Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn failed: {e}"))?;
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("missing stdout".to_owned());
    };
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("flash-pkg-info".to_owned())
        .spawn(move || {
            let mut buf = Vec::new();
            let res = stdout
                .by_ref()
                .take((PACMAN_INFO_CAP + 1) as u64)
                .read_to_end(&mut buf);
            let _ = tx.send(res.map(|_| buf));
        })
        .map_err(|e| format!("reader spawn failed: {e}"))?;

    match rx.recv_timeout(INFO_TIMEOUT) {
        Ok(Ok(buf)) if buf.len() <= PACMAN_INFO_CAP => {
            let status = child.wait().map_err(|e| format!("wait failed: {e}"))?;
            if status.success() && !buf.is_empty() {
                Ok(buf)
            } else {
                Err("command returned non-zero status".to_owned())
            }
        }
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            Err("package info timed out or exceeded cap".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_details_page_with_metadata_and_description() {
        let fields = vec![
            ("Name".to_owned(), "ripgrep".to_owned()),
            ("Version".to_owned(), "14.1.1-1".to_owned()),
            (
                "Description".to_owned(),
                "Line-oriented search tool".to_owned(),
            ),
        ];
        let page = build_details_page("ripgrep", "Installed (pacman)", &fields);
        assert!(
            page.runs
                .iter()
                .any(|r| r.block == flash_pages::model::DocBlock::Title && r.text == "ripgrep")
        );
        assert!(page.runs.iter().any(|r| r.text == "14.1.1-1"));
        assert!(page.runs.iter().any(|r| r.text.contains("Line-oriented")));
    }
}
