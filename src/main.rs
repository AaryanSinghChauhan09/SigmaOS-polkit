// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! polkit — inspect SigmaOS polkit policy, localauthority, and rules.
//!
//! Usage:
//!   polkit actions [filter]              List registered actions
//!   polkit action <id>                   Show one action's defaults
//!   polkit pkla                          List .pkla grants
//!   polkit check <action> [--user U] [--inactive]
//!                                        Show effective grant for a subject
//!   polkit rules                         List JavaScript .rules files
//!
//! Reads /usr/share/polkit-1/actions, /etc/polkit-1/localauthority,
//! /var/lib/polkit-1/localauthority, /etc|/usr/share/polkit-1/rules.d.

use sigmaos_polkit::polkit::{self, AuthLevel, PolicyAction};
use std::io::Write;
use std::process::Command;

macro_rules! outln {
    ($($a:tt)*) => {{ let _ = writeln!(std::io::stdout(), $($a)*); }};
}
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> ! {
    eprintln!("usage: polkit actions [filter] | action <id> | pkla | check <action> [--user U] [--inactive] | rules");
    std::process::exit(2);
}

fn all_actions() -> Vec<(PathBuf, PolicyAction)> {
    let mut out = Vec::new();
    for (file, actions) in polkit::load_policy_dir(&polkit::actions_dir()) {
        for a in actions {
            out.push((file.clone(), a));
        }
    }
    out.sort_by(|a, b| a.1.id.cmp(&b.1.id));
    out
}

fn find_action(id: &str) -> Option<PolicyAction> {
    all_actions()
        .into_iter()
        .find(|(_, a)| a.id == id)
        .map(|(_, a)| a)
}

fn all_pkla() -> Vec<polkit::PklaFile> {
    let mut out = Vec::new();
    for d in polkit::pkla_dirs() {
        out.extend(polkit::load_pkla_dir(&d));
    }
    out
}

fn fmt_level(l: &Option<AuthLevel>) -> String {
    l.as_ref()
        .map(|a| a.as_str().to_string())
        .unwrap_or_else(|| "-".into())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { usage() };

    match cmd.as_str() {
        "actions" => {
            let filter = args.get(1).map(|s| s.to_lowercase());
            let mut n = 0;
            for (_, a) in all_actions() {
                if let Some(f) = &filter {
                    if !a.id.to_lowercase().contains(f.as_str())
                        && !a.description.to_lowercase().contains(f.as_str())
                    {
                        continue;
                    }
                }
                outln!("{}\t{}", a.id, a.description);
                n += 1;
            }
            eprintln!("# {n} actions");
            ExitCode::SUCCESS
        }
        "action" => {
            let Some(id) = args.get(1) else { usage() };
            match find_action(id) {
                Some(a) => {
                    outln!("id:          {}", a.id);
                    outln!("description: {}", a.description);
                    if !a.message.is_empty() {
                        outln!("message:     {}", a.message);
                    }
                    outln!("allow_any:      {}", fmt_level(&a.defaults.allow_any));
                    outln!("allow_inactive: {}", fmt_level(&a.defaults.allow_inactive));
                    outln!("allow_active:   {}", fmt_level(&a.defaults.allow_active));
                    for (k, v) in &a.annotate {
                        outln!("annotate {k}: {v}");
                    }
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("polkit: unknown action {id}");
                    ExitCode::FAILURE
                }
            }
        }
        "pkla" => {
            let files = all_pkla();
            if files.is_empty() {
                outln!("# no .pkla files found");
            }
            for f in &files {
                outln!("{}", f.path.display());
                for loc in &f.locations {
                    outln!(
                        "  allow_any={} inactive={} active={}",
                        fmt_level(&loc.allow_any),
                        fmt_level(&loc.allow_inactive),
                        fmt_level(&loc.allow_active)
                    );
                    for m in &loc.matches {
                        outln!(
                            "    match action={} user={} group={}",
                            m.action.as_deref().unwrap_or("*"),
                            m.user.as_deref().unwrap_or("*"),
                            m.group.as_deref().unwrap_or("*")
                        );
                    }
                }
            }
            ExitCode::SUCCESS
        }
        "check" => {
            let Some(id) = args.get(1) else { usage() };
            let user = args
                .iter()
                .position(|a| a == "--user")
                .and_then(|i| args.get(i + 1))
                .cloned()
                .or_else(|| std::env::var("USER").ok())
                .unwrap_or_else(|| "unknown".into());
            let active = !args.iter().any(|a| a == "--inactive");
            // group lookup: single primary group via `id -gn`
            let group = Command::new("id")
                .args(["-gn", &user])
                .output()
                .ok()
                .and_then(|o| {
                    if o.status.success() {
                        String::from_utf8(o.stdout)
                            .ok()
                            .map(|s| s.trim().to_string())
                    } else {
                        None
                    }
                });
            let files = all_pkla();
            match polkit::evaluate_pkla(&files, id, &user, group.as_deref(), active) {
                Some(l) => outln!(
                    "pkla grant for {id} as {user} ({}): {}",
                    if active { "active" } else { "inactive" },
                    l.as_str()
                ),
                None => outln!("no pkla grant for {id} as {user}"),
            }
            match find_action(id) {
                Some(a) => {
                    let d = if active {
                        &a.defaults.allow_active
                    } else {
                        &a.defaults.allow_inactive
                    };
                    outln!("policy default: {}", fmt_level(d));
                }
                None => outln!("(action not in .policy files)"),
            }
            ExitCode::SUCCESS
        }
        "rules" => {
            for r in polkit::rules_files() {
                outln!("{}", r.display());
            }
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
