//! polkit policy inspection — the declarative half of polkit.
//!
//! Two real formats are parsed:
//!
//! * `.policy` files (`/usr/share/polkit-1/actions/*.policy`): action ids,
//!   descriptions, and `<defaults>` (`allow_any`/`allow_inactive`/
//!   `allow_active` → `yes|no|auth_self|auth_admin|...`).
//! * `.pkla` files (`/etc/polkit-1/localauthority/*.pkla`):
//!   `<localAuthority>` with `<location>` allow-values and `<match>`
//!   blocks (`<action>`/`<user>`/`<group>` glob patterns).
//!
//! `.rules` files are JavaScript and are *not* evaluated — they are
//! listed by name only via `rules_files()`.
//!
//! Parsing is line-oriented: these files are machine-generated XML with
//! one element per line, which keeps this dependency-free.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

// ============================================================================
// .policy FILES
// ============================================================================

/// Implicit authorization for one subject kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthLevel {
    Yes,
    No,
    AuthSelf,
    AuthSelfKeep,
    AuthAdmin,
    AuthAdminKeep,
    Unknown(String),
}

impl AuthLevel {
    fn parse(s: &str) -> Self {
        match s.trim() {
            "yes" => Self::Yes,
            "no" => Self::No,
            "auth_self" => Self::AuthSelf,
            "auth_self_keep" => Self::AuthSelfKeep,
            "auth_admin" => Self::AuthAdmin,
            "auth_admin_keep" => Self::AuthAdminKeep,
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Yes => "yes",
            Self::No => "no",
            Self::AuthSelf => "auth_self",
            Self::AuthSelfKeep => "auth_self_keep",
            Self::AuthAdmin => "auth_admin",
            Self::AuthAdminKeep => "auth_admin_keep",
            Self::Unknown(s) => s.as_str(),
        }
    }
}

/// Per-subject defaults inside `<defaults>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionDefaults {
    pub allow_any: Option<AuthLevel>,
    pub allow_inactive: Option<AuthLevel>,
    pub allow_active: Option<AuthLevel>,
}

/// One `<action>` from a .policy file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyAction {
    pub id: String,
    pub description: String,
    pub message: String,
    pub defaults: ActionDefaults,
    /// `<annotate key="...">value</annotate>` pairs (e.g. exec path, widget).
    pub annotate: BTreeMap<String, String>,
}

/// Extract text content of the first `<tag ...>...</tag>` (attributes ok).
fn tag_text(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = block.find(&open)?;
    let rest = &block[start..];
    let end = rest.find(&close)?;
    let inner_start = rest.find('>')? + 1;
    let inner = &rest[inner_start..end];
    let text = inner.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

/// Extract the `attr="value"` attribute from a tag like `<action id="x">`.
fn tag_attr(tag: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let start = tag.find(&needle)? + needle.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Parse one `.policy` file into its actions.
pub fn parse_policy(text: &str) -> Vec<PolicyAction> {
    let mut actions = Vec::new();
    // Split on <action ...> boundaries; each chunk runs to </action>.
    let mut rest = text;
    while let Some(aopen) = rest.find("<action") {
        let after_open = &rest[aopen..];
        let tag_end = after_open
            .find('>')
            .map(|i| i + 1)
            .unwrap_or(after_open.len());
        let open_tag = &after_open[..tag_end];
        let Some(id) = tag_attr(open_tag, "id") else {
            rest = &rest[aopen + 7..];
            continue;
        };
        let Some(close) = after_open.find("</action>") else {
            break;
        };
        let body = &after_open[tag_end..close];
        let mut defaults = ActionDefaults::default();
        if let (Some(dstart), Some(dend)) = (body.find("<defaults>"), body.find("</defaults>")) {
            let dbody = &body[dstart..dend];
            for (tag, slot) in [
                ("allow_any", &mut defaults.allow_any),
                ("allow_inactive", &mut defaults.allow_inactive),
                ("allow_active", &mut defaults.allow_active),
            ] {
                if let Some(v) = tag_text(dbody, tag) {
                    *slot = Some(AuthLevel::parse(&v));
                }
            }
        }
        // annotates
        let mut annotate = BTreeMap::new();
        let mut scan = body;
        while let Some(pos) = scan.find("<annotate") {
            let seg = &scan[pos..];
            let Some(gt) = seg.find('>') else { break };
            let open = &seg[..=gt];
            let Some(key) = tag_attr(open, "key") else {
                scan = &seg[gt + 1..];
                continue;
            };
            let Some(ct) = seg.find("</annotate>") else {
                break;
            };
            let val_start = gt + 1;
            let val = seg[val_start..ct].trim().to_string();
            if !val.is_empty() {
                annotate.insert(key, val);
            }
            scan = &seg[ct + 10..];
        }
        actions.push(PolicyAction {
            id,
            description: tag_text(body, "description").unwrap_or_default(),
            message: tag_text(body, "message").unwrap_or_default(),
            defaults,
            annotate,
        });
        rest = &rest[aopen + close + 9..];
    }
    actions
}

/// Load every `*.policy` file in `dir` (default actions dir).
pub fn load_policy_dir(dir: &Path) -> Vec<(PathBuf, Vec<PolicyAction>)> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "policy").unwrap_or(false))
        .collect();
    files.sort();
    for f in files {
        if let Ok(text) = fs::read_to_string(&f) {
            out.push((f, parse_policy(&text)));
        }
    }
    out
}

/// Default polkit actions dir.
pub fn actions_dir() -> PathBuf {
    PathBuf::from("/usr/share/polkit-1/actions")
}

// ============================================================================
// .pkla FILES
// ============================================================================

/// A `<match>` block: glob patterns for action/user/group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PklaMatch {
    pub action: Option<String>,
    pub user: Option<String>,
    pub group: Option<String>,
}

/// A `<location>` block: implicit auth for any/inactive/active subjects,
/// applying to the `<match>` blocks that follow it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PklaLocation {
    pub allow_any: Option<AuthLevel>,
    pub allow_inactive: Option<AuthLevel>,
    pub allow_active: Option<AuthLevel>,
    pub matches: Vec<PklaMatch>,
}

/// Parsed `.pkla` localauthority file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PklaFile {
    pub path: PathBuf,
    pub locations: Vec<PklaLocation>,
}

/// Extract all `<tag>...</tag>` values (possibly several) in order.
fn all_tag_texts(block: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut scan = block;
    while let Some(pos) = scan.find(&open) {
        let seg = &scan[pos..];
        let Some(gt) = seg.find('>') else { break };
        let Some(ct) = seg[gt..].find(&close) else {
            break;
        };
        let val = seg[gt + 1..gt + ct].trim().to_string();
        if !val.is_empty() {
            out.push(val);
        }
        scan = &seg[gt + ct + close.len()..];
    }
    out
}

fn first_tag_text(block: &str, tag: &str) -> Option<String> {
    all_tag_texts(block, tag).into_iter().next()
}

/// Parse a `.pkla` XML document. `<location>` blocks set allow-values;
/// `<match>` blocks that follow (at the same level) bind action/user/group
/// globs to the most recent location.
pub fn parse_pkla(text: &str) -> Vec<PklaLocation> {
    let mut locations: Vec<PklaLocation> = Vec::new();
    let mut scan = text;
    loop {
        // Find the next <location or <match, whichever comes first.
        let lpos = scan.find("<location");
        let mpos = scan.find("<match");
        match (lpos, mpos) {
            (Some(l), Some(m)) if m < l => {
                // match before next location -> belongs to last location
                if let Some(last) = locations.last_mut() {
                    if let Some(mm) = parse_match_block(&scan[m..]) {
                        last.matches.push(mm);
                        scan = advance_past(&scan[m..], "</match>");
                        continue;
                    }
                }
                // orphan match before any location: skip it
                scan = advance_past(&scan[m..], "</match>");
            }
            (Some(l), _) => {
                let seg = &scan[l..];
                let Some(close) = seg.find("</location>") else {
                    break;
                };
                let gt = seg.find('>').unwrap_or(0);
                let body = &seg[gt + 1..close];
                locations.push(PklaLocation {
                    allow_any: first_tag_text(body, "allow_any").map(|v| AuthLevel::parse(&v)),
                    allow_inactive: first_tag_text(body, "allow_inactive")
                        .map(|v| AuthLevel::parse(&v)),
                    allow_active: first_tag_text(body, "allow_active")
                        .map(|v| AuthLevel::parse(&v)),
                    matches: Vec::new(),
                });
                scan = &seg[close + "</location>".len()..];
            }
            (None, Some(m)) => {
                if let Some(last) = locations.last_mut() {
                    if let Some(mm) = parse_match_block(&scan[m..]) {
                        last.matches.push(mm);
                    }
                }
                scan = advance_past(&scan[m..], "</match>");
            }
            (None, None) => break,
        }
    }
    locations
}

/// Advance `s` past the first occurrence of `needle` (or to end).
fn advance_past<'a>(s: &'a str, needle: &str) -> &'a str {
    s.find(needle).map(|i| &s[i + needle.len()..]).unwrap_or("")
}

/// Parse one `<match>...</match>` block starting at its open tag.
fn parse_match_block(seg: &str) -> Option<PklaMatch> {
    let gt = seg.find('>')?;
    let close = seg.find("</match>")?;
    let body = &seg[gt + 1..close];
    Some(PklaMatch {
        action: first_tag_text(body, "action"),
        user: first_tag_text(body, "user"),
        group: first_tag_text(body, "group"),
    })
}

/// Load all `.pkla` files in `dir` (non-recursive).
pub fn load_pkla_dir(dir: &Path) -> Vec<PklaFile> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "pkla").unwrap_or(false))
        .collect();
    files.sort();
    for f in files {
        if let Ok(text) = fs::read_to_string(&f) {
            out.push(PklaFile {
                path: f,
                locations: parse_pkla(&text),
            });
        }
    }
    out
}

/// Default localauthority dirs that may hold `.pkla` files.
pub fn pkla_dirs() -> Vec<PathBuf> {
    [
        "/etc/polkit-1/localauthority/50-local.d",
        "/var/lib/polkit-1/localauthority/10-vendor.d",
        "/usr/share/polkit-1/localauthority",
    ]
    .iter()
    .map(PathBuf::from)
    .filter(|d| d.is_dir())
    .collect()
}

/// `.rules` files are JavaScript — list names only, no evaluation.
pub fn rules_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for base in [
        PathBuf::from("/etc/polkit-1/rules.d"),
        PathBuf::from("/usr/share/polkit-1/rules.d"),
    ] {
        if let Ok(rd) = fs::read_dir(&base) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "rules").unwrap_or(false) {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

/// Simple glob match supporting `*` and `?` (polkit pkla patterns).
pub fn glob_match(pattern: &str, text: &str) -> bool {
    // Anchored full match; `*` -> any run, `?` -> single char.
    fn inner(p: &[u8], t: &[u8]) -> bool {
        if p.is_empty() {
            return t.is_empty();
        }
        match p[0] {
            b'*' => {
                // collapse consecutive stars
                let mut i = 0;
                while i < p.len() && p[i] == b'*' {
                    i += 1;
                }
                if i == p.len() {
                    return true;
                }
                for k in 0..=t.len() {
                    if inner(&p[i..], &t[k..]) {
                        return true;
                    }
                }
                false
            }
            b'?' => !t.is_empty() && inner(&p[1..], &t[1..]),
            c => !t.is_empty() && t[0] == c && inner(&p[1..], &t[1..]),
        }
    }
    inner(pattern.as_bytes(), text.as_bytes())
}

/// Evaluate pkla grants for an action against subject attributes.
/// Returns the first matching allow-value for the given subject kind
/// (`any`/`inactive`/`active`), or None.
pub fn evaluate_pkla(
    files: &[PklaFile],
    action_id: &str,
    user: &str,
    group: Option<&str>,
    active: bool,
) -> Option<AuthLevel> {
    for f in files {
        for loc in &f.locations {
            for m in &loc.matches {
                let action_ok = m
                    .action
                    .as_deref()
                    .map(|p| glob_match(p, action_id))
                    .unwrap_or(true);
                let user_ok = m
                    .user
                    .as_deref()
                    .map(|p| glob_match(p, user))
                    .unwrap_or(true);
                let group_ok = match (&m.group, group) {
                    (Some(p), Some(g)) => glob_match(p, g),
                    (Some(_), None) => false,
                    (None, _) => true,
                };
                if action_ok && user_ok && group_ok {
                    return if active {
                        loc.allow_active
                            .clone()
                            .or(loc.allow_inactive.clone())
                            .or(loc.allow_any.clone())
                    } else {
                        loc.allow_inactive.clone().or(loc.allow_any.clone())
                    };
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICY: &str = r#"<?xml version="1.0"?>
<policyconfig>
  <vendor>Example</vendor>
  <action id="org.example.reboot">
    <description>Reboot the system</description>
    <message>Authentication is required to reboot</message>
    <defaults>
      <allow_any>auth_admin</allow_any>
      <allow_inactive>auth_admin</allow_inactive>
      <allow_active>yes</allow_active>
    </defaults>
    <annotate key="org.freedesktop.policykit.exec.path">/sbin/reboot</annotate>
  </action>
</policyconfig>"#;

    #[test]
    fn test_parse_policy_action() {
        // Arrange + Act
        let actions = parse_policy(POLICY);

        // Assert
        assert_eq!(actions.len(), 1);
        let a = &actions[0];
        assert_eq!(a.id, "org.example.reboot");
        assert_eq!(a.description, "Reboot the system");
        assert_eq!(a.defaults.allow_active, Some(AuthLevel::Yes));
        assert_eq!(a.defaults.allow_any, Some(AuthLevel::AuthAdmin));
        assert_eq!(
            a.annotate
                .get("org.freedesktop.policykit.exec.path")
                .unwrap(),
            "/sbin/reboot"
        );
    }

    #[test]
    fn test_parse_pkla() {
        // Arrange
        let text = r#"<localAuthority>
  <location>
    <allow_active>yes</allow_active>
    <allow_inactive>auth_admin</allow_inactive>
  </location>
  <match>
    <action>org.freedesktop.login1.reboot</action>
    <user>alice</user>
  </match>
</localAuthority>"#;

        // Act
        let locs = parse_pkla(text);

        // Assert
        assert_eq!(locs.len(), 1);
        assert_eq!(locs[0].allow_active, Some(AuthLevel::Yes));
        assert_eq!(locs[0].matches[0].user.as_deref(), Some("alice"));
    }

    #[test]
    fn test_glob_match() {
        // Arrange + Act + Assert
        assert!(glob_match(
            "org.freedesktop.*",
            "org.freedesktop.login1.reboot"
        ));
        assert!(glob_match("*.reboot", "org.x.reboot"));
        assert!(!glob_match("org.freedesktop.*", "com.other.thing"));
        assert!(glob_match("user?", "user1"));
        assert!(!glob_match("user?", "user12"));
    }

    #[test]
    fn test_evaluate_pkla() {
        // Arrange
        let text = r#"<localAuthority>
  <location><allow_active>yes</allow_active></location>
  <match><action>org.example.*</action><user>alice</user></match>
</localAuthority>"#;
        let files = vec![PklaFile {
            path: PathBuf::from("t.pkla"),
            locations: parse_pkla(text),
        }];

        // Act + Assert
        assert_eq!(
            evaluate_pkla(&files, "org.example.reboot", "alice", None, true),
            Some(AuthLevel::Yes)
        );
        assert_eq!(
            evaluate_pkla(&files, "org.example.reboot", "bob", None, true),
            None
        );
    }
}
