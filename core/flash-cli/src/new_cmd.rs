//! `flash new`: scaffold a new plugin folder using `flash-plugin-scaffold`.

use std::path::PathBuf;

use flash_plugin_scaffold::{
    ScaffoldRequest, TEMPLATES, default_keyword, find_template, scaffold_plugin, slug,
};

const USAGE: &str = "\
usage: flash new <name> [--template <id>] [--author <author>] [--keyword <kw> | --no-keyword] [--dir <parent>]
       flash new --list-templates";

struct NewArgs {
    name: Option<String>,
    template: String,
    author: String,
    keyword: Option<String>,
    no_keyword: bool,
    parent_dir: PathBuf,
    list_templates: bool,
}

enum ParseOutcome {
    Help,
    Args(NewArgs),
    Error,
}

/// Parses arguments and runs `flash new`.
pub fn run_new_args(rest: &[String]) -> i32 {
    let args = match parse_new_args(rest) {
        ParseOutcome::Help => {
            println!("{USAGE}");
            return 0;
        }
        ParseOutcome::Error => {
            eprintln!("{USAGE}");
            return 2;
        }
        ParseOutcome::Args(args) => args,
    };

    if args.list_templates {
        print_templates();
        return 0;
    }

    let Some(plugin_name) = args.name else {
        eprintln!("{USAGE}");
        return 2;
    };
    if find_template(&args.template).is_none() {
        eprintln!("flash new: unknown template \"{}\"", args.template);
        eprintln!("available templates:");
        print_templates();
        return 2;
    }

    let derived_kw = if args.no_keyword {
        None
    } else if let Some(kw) = args.keyword {
        Some(kw)
    } else {
        let s = slug(&plugin_name);
        (!s.is_empty()).then(|| default_keyword(&s))
    };

    let req = ScaffoldRequest {
        template_id: &args.template,
        name: &plugin_name,
        author: &args.author,
        keyword: derived_kw.as_deref(),
        parent_dir: &args.parent_dir,
    };
    match scaffold_plugin(&req) {
        Ok(out) => {
            println!("Created {} ({})", out.folder.display(), out.id);
            println!("  template: {}", args.template);
            if let Some(kw) = &out.keyword {
                println!("  keyword:  {kw}");
            }
            println!();
            println!("Next steps:");
            println!("  cd {}", out.folder.display());
            println!("  flash check");
            println!("  flash dev");
            0
        }
        Err(err) => {
            eprintln!("flash new: {err}");
            1
        }
    }
}

fn parse_new_args(rest: &[String]) -> ParseOutcome {
    let mut args = NewArgs {
        name: None,
        template: "list".to_owned(),
        author: "local".to_owned(),
        keyword: None,
        no_keyword: false,
        parent_dir: PathBuf::from("."),
        list_templates: false,
    };

    let mut idx = 0;
    while idx < rest.len() {
        let arg = rest[idx].as_str();
        match arg {
            "--help" | "-h" => return ParseOutcome::Help,
            "--list-templates" => {
                args.list_templates = true;
                idx += 1;
            }
            "--template" | "-t" => {
                let Some(val) = rest.get(idx + 1) else {
                    return ParseOutcome::Error;
                };
                args.template.clone_from(val);
                idx += 2;
            }
            "--author" | "-a" => {
                let Some(val) = rest.get(idx + 1) else {
                    return ParseOutcome::Error;
                };
                args.author.clone_from(val);
                idx += 2;
            }
            "--keyword" | "-k" => {
                let Some(val) = rest.get(idx + 1) else {
                    return ParseOutcome::Error;
                };
                args.keyword = Some(val.clone());
                idx += 2;
            }
            "--no-keyword" => {
                args.no_keyword = true;
                idx += 1;
            }
            "--dir" | "-d" => {
                let Some(val) = rest.get(idx + 1) else {
                    return ParseOutcome::Error;
                };
                args.parent_dir = PathBuf::from(val);
                idx += 2;
            }
            other if args.name.is_none() && !other.starts_with('-') => {
                args.name = Some(other.to_owned());
                idx += 1;
            }
            _ => return ParseOutcome::Error,
        }
    }
    ParseOutcome::Args(args)
}

fn print_templates() {
    for spec in TEMPLATES {
        println!("  {:<15} {} — {}", spec.id, spec.name, spec.description);
    }
}
