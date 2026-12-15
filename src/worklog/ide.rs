//! VS Code, code-server et VS Code Remote-SSH vus depuis le titre de la fenêtre active.
//!
//! Perch ne lit rien d'autre que le titre (pas d'accès au dépôt ni à la machine distante). Titres reconnus :
//!   « main.rs - perch - Visual Studio Code »                         (local)
//!   « main.rs - perch [SSH: devbox] - Visual Studio Code »           (Remote-SSH, titre par défaut)
//!   « main.rs - perch - code-server - Personnel - Microsoft Edge »   (code-server dans le navigateur)
//! La branche n'apparaît que si le titre de VS Code la contient ; réglage conseillé (settings.json) :
//!   "window.title": "${activeEditorShort}${separator}${rootName}${separator}${activeRepositoryBranchName}${separator}${remoteName}${separator}${appName}"
//! ce qui donne « main.rs - perch - feature/ABC-123-login - SSH: devbox - Visual Studio Code ».

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Where {
    Local,
    /// Remote-SSH : nom d'hôte (« coder.ws » pour un espace Coder ouvert depuis VS Code).
    Ssh(String),
    /// code-server (ou VS Code pour le Web) dans le navigateur.
    Browser,
    /// Autre distant : WSL, Dev Container, Codespaces…
    Remote(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ide {
    pub at: Where,
    pub folder: Option<String>,
    pub branch: Option<String>,
}

impl Ide {
    /// « VS Code · devbox », « code-server », « VS Code · WSL: Ubuntu »…
    pub fn place(&self) -> String {
        match &self.at {
            Where::Local => "VS Code".into(),
            Where::Ssh(h) => match h.strip_prefix("coder.") { Some(w) => format!("Coder · {w}"), None => format!("VS Code · {h}") },
            Where::Browser => "code-server".into(),
            Where::Remote(r) => format!("VS Code · {r}"),
        }
    }
    /// « perch · feature/login » (ou ce qu'on en connaît).
    pub fn label(&self) -> Option<String> {
        match (&self.folder, &self.branch) {
            (Some(f), Some(b)) => Some(format!("{f} · {b}")),
            (Some(f), None) => Some(f.clone()),
            (None, Some(b)) => Some(b.clone()),
            (None, None) => None,
        }
    }
}

const APPS: [&str; 6] = ["Visual Studio Code", "Visual Studio Code - Insiders", "Code - OSS", "VSCodium", "code-server", "Visual Studio Code for the Web"];

fn split(title: &str) -> Vec<String> {
    let mut t = title.replace(['\u{200b}', '\u{200e}'], "");
    for sep in [" — ", " – "] { t = t.replace(sep, " - "); }
    t.split(" - ").map(|s| s.trim().trim_start_matches('●').trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Un remoteName seul : « SSH: devbox », « WSL: Ubuntu », « Dev Container: x », « Codespaces: y ».
fn remote_of(s: &str) -> Option<Where> {
    let (kind, rest) = s.split_once(':')?;
    let (kind, rest) = (kind.trim(), rest.trim());
    if rest.is_empty() || kind.is_empty() || kind.len() > 20 { return None; }
    match kind {
        "SSH" => Some(Where::Ssh(rest.to_string())),
        "WSL" | "Dev Container" | "Codespaces" | "Container" | "Tunnel" => Some(Where::Remote(format!("{kind}: {rest}"))),
        _ => None,
    }
}

fn looks_like_branch(s: &str) -> bool {
    if s.contains(' ') || s.len() > 120 { return false; }
    if matches!(s, "main" | "master" | "develop" | "dev" | "trunk") { return true; }
    // feature/x, fix/ABC-12-y, ABC-12-y ; pas un fichier (« main.rs ») ni un chemin Windows
    let file = s.rsplit_once('.').is_some_and(|(_, e)| (1..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()));
    !file && !s.contains('\\') && (s.contains('/') || key_like(s))
}

fn key_like(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_alphabetic() { i += 1; }
    i >= 2 && i + 1 < b.len() && b[i] == b'-' && b[i + 1].is_ascii_digit()
}

/// Lit un titre de fenêtre ; None si ce n'est pas VS Code / code-server.
pub fn parse(title: &str) -> Option<Ide> {
    let mut parts = split(title);
    let app = parts.iter().rposition(|p| APPS.iter().any(|a| p.eq_ignore_ascii_case(a)))?;
    let browser = parts[app].eq_ignore_ascii_case("code-server") || parts[app].ends_with("for the Web") || parts[app + 1..].iter().any(|p| p != "Insiders");
    parts.truncate(app);
    let mut at = if browser { Where::Browser } else { Where::Local };
    let mut branch = None;
    let mut rest: Vec<String> = Vec::new();
    for p in parts {
        // « perch [SSH: devbox] » (titre par défaut de Remote-SSH)
        let p = match p.rfind(" [").filter(|_| p.ends_with(']')) {
            Some(i) => {
                if let Some(w) = remote_of(&p[i + 2..p.len() - 1]) { at = w; }
                p[..i].trim().to_string()
            }
            None => p,
        };
        if let Some(w) = remote_of(&p) { at = w; continue; }
        if branch.is_none() && !rest.is_empty() && looks_like_branch(&p) { branch = Some(p); continue; }
        rest.push(p);
    }
    // un seul morceau : le dossier ; sinon le premier est le fichier ouvert, le dernier le dossier
    let folder = match rest.len() { 0 => None, 1 => rest.pop(), _ => rest.pop() };
    let folder = folder.filter(|f| !f.starts_with("Welcome") && !f.starts_with("Bienvenue") && f != "Untitled-1");
    Some(Ide { at, folder, branch })
}

/// Clé de ticket dans le nom de branche (« feature/abc-123-login » → ABC-123) ; `projects` = préfixes connus
/// (si la liste est vide, seule une clé en majuscules est acceptée).
pub fn branch_key(branch: &str, projects: &[String]) -> Option<String> {
    for seg in branch.split(['/', '_']) {
        if !key_like(seg) { continue; }
        let n = seg.bytes().take_while(|c| c.is_ascii_alphabetic()).count();
        let proj = &seg[..n];
        let digits: String = seg[n + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
        let upper = proj.chars().all(|c| c.is_ascii_uppercase());
        if upper || projects.iter().any(|p| p.eq_ignore_ascii_case(proj)) { return Some(format!("{}-{digits}", proj.to_ascii_uppercase())); }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local() {
        let i = parse("main.rs - perch - Visual Studio Code").unwrap();
        assert_eq!(i, Ide { at: Where::Local, folder: Some("perch".into()), branch: None });
        assert_eq!(i.place(), "VS Code");
    }
    #[test]
    fn ssh_default_title() {
        let i = parse("● main.rs - perch [SSH: devbox] - Visual Studio Code").unwrap();
        assert_eq!(i.at, Where::Ssh("devbox".into()));
        assert_eq!(i.folder.as_deref(), Some("perch"));
        assert_eq!(parse("app [SSH: coder.ws1] - Visual Studio Code").unwrap().place(), "Coder · ws1");
    }
    #[test]
    fn recommended_title_with_branch() {
        let i = parse("main.rs — perch — feature/ABC-123-login — SSH: devbox — Visual Studio Code").unwrap();
        assert_eq!(i.at, Where::Ssh("devbox".into()));
        assert_eq!(i.branch.as_deref(), Some("feature/ABC-123-login"));
        assert_eq!(i.folder.as_deref(), Some("perch"));
        assert_eq!(i.label().unwrap(), "perch · feature/ABC-123-login");
    }
    #[test]
    fn code_server_in_edge() {
        let i = parse("app.ts - web - main - code-server - Personnel - Microsoft\u{200b} Edge").unwrap();
        assert_eq!(i.at, Where::Browser);
        assert_eq!(i.folder.as_deref(), Some("web"));
        assert_eq!(i.branch.as_deref(), Some("main"));
    }
    #[test]
    fn insiders_is_local() { assert_eq!(parse("a.rs - perch - Visual Studio Code - Insiders").unwrap().at, Where::Local); }
    #[test]
    fn not_an_editor() {
        assert!(parse("Inbox - Outlook").is_none());
        assert!(parse("Visual Studio Code docs - Microsoft Edge").is_none());
    }
    #[test]
    fn file_is_not_a_branch() {
        let i = parse("lib.rs - src/lib.rs - perch - Visual Studio Code").unwrap();
        assert_eq!(i.folder.as_deref(), Some("perch"));
    }
    #[test]
    fn keys_from_branch() {
        assert_eq!(branch_key("feature/ABC-123-login", &[]).as_deref(), Some("ABC-123"));
        assert_eq!(branch_key("fix/abc-7_retry", &["ABC".into()]).as_deref(), Some("ABC-7"));
        assert_eq!(branch_key("fix/abc-7", &[]), None);
        assert_eq!(branch_key("main", &[]), None);
        assert_eq!(branch_key("utf-8-cleanup", &["ABC".into()]), None);
    }
}
