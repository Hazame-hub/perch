//! pamssh (clés SSH CyberArk) : Perch lit seulement `pamssh status --json` (aucun secret dedans) et lance
//! `pamssh open …` / `pamssh disconnect …`. Le mot de passe, le code MFA et le jeton CyberArk ne passent
//! jamais par Perch : pamssh les demande dans sa propre fenêtre de terminal.
use chrono::DateTime;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Host { pub alias: String, pub target: String, pub account: String }

/// Poste ou serveur Windows ouvert en bureau à distance (pamssh 0.8+, `pamssh open --rdp <alias>`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rdp { pub alias: String, pub target: String, pub account: String, pub workstation: bool }

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Session { pub pid: u32, pub alias: String }

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Status {
    pub agent: bool,
    /// pamssh utilise son propre agent (v0.6+) : il démarre tout seul, « arrêté » n'est pas une panne
    pub own_agent: bool,
    pub loaded: bool,
    pub valid: bool,
    /// fin de validité de la clé (ms epoch)
    pub expires: Option<i64>,
    pub hosts: Vec<Host>,
    /// bureaux à distance (vide avant pamssh 0.8)
    pub rdp: Vec<Rdp>,
    /// session CyberArk ouverte (pamssh 0.9+) : RDP et renouvellement de clé sans MFA jusqu'à cette heure (ms)
    pub signin: Option<i64>,
    pub sessions: Vec<Session>,
}

impl Status {
    pub fn connected(&self, alias: &str) -> bool { self.sessions.iter().any(|s| s.alias == alias) }
}

fn s(v: &serde_json::Value, k: &str) -> String { v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string() }

/// Sortie de `pamssh status --json` (format version 1). None si ce n'est pas ce format.
pub fn parse_status(body: &str) -> Option<Status> {
    let v: serde_json::Value = serde_json::from_str(body.trim().trim_start_matches('\u{feff}')).ok()?;
    if v.get("version")?.as_i64()? != 1 { return None; }
    let key = v.get("key").cloned().unwrap_or_default();
    let flag = |k: &str| key.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
    let mut hosts: Vec<Host> = v.get("hosts").and_then(|h| h.as_array()).map(|a| a.iter()
        .map(|h| Host { alias: s(h, "alias"), target: s(h, "target"), account: s(h, "account") })
        .filter(|h| alias_ok(&h.alias)).collect()).unwrap_or_default();
    hosts.sort_by(|a, b| a.alias.cmp(&b.alias));
    let mut rdp: Vec<Rdp> = v.get("rdp_hosts").and_then(|h| h.as_array()).map(|a| a.iter()
        .map(|h| Rdp { alias: s(h, "alias"), target: s(h, "target"), account: s(h, "account"), workstation: h.get("workstation").and_then(|w| w.as_bool()).unwrap_or(false) })
        .filter(|h| alias_ok(&h.alias)).collect()).unwrap_or_default();
    rdp.sort_by(|a, b| a.alias.cmp(&b.alias));
    let sessions = v.get("sessions").and_then(|h| h.as_array()).map(|a| a.iter()
        .map(|x| Session { pid: x.get("pid").and_then(|p| p.as_u64()).unwrap_or(0) as u32, alias: s(x, "alias") }).collect()).unwrap_or_default();
    Some(Status {
        agent: v.get("agent").and_then(|a| a.as_str()) == Some("running"),
        own_agent: v.get("agent_kind").and_then(|a| a.as_str()) == Some("pamssh"),
        loaded: flag("loaded"),
        valid: flag("valid"),
        expires: key.get("expires_at").and_then(|x| x.as_str()).and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis()),
        hosts,
        rdp,
        signin: v.get("signin").filter(|x| x.get("active").and_then(|a| a.as_bool()) == Some(true))
            .map(|x| x.get("expires_at").and_then(|t| t.as_str()).and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis()).unwrap_or(i64::MAX)),
        sessions,
    })
}

/// Un alias sûr à passer en argument (pas d'espace ni de caractère de shell).
pub fn alias_ok(a: &str) -> bool {
    !a.is_empty() && a.len() <= 80 && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_.@".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn statut() {
        let st = parse_status(r#"{"version": 1, "agent": "running",
 "key": {"loaded": true, "valid": true, "expires_at": "2026-12-15T16:00:00.123+00:00",
         "remaining_seconds": 14100, "needs_refresh": false, "expiry_source": "configured"},
 "hosts": [{"alias": "web01", "target": "web01.example.test", "account": "adm.jdoe", "proxy": "T1"},
           {"alias": "app01", "target": "app01.example.test", "account": "adm.jdoe", "proxy": "T1"},
           {"alias": "bad alias", "target": "x"}],
 "sessions": [{"pid": 1234, "alias": "app01", "target": "app01.example.test"}]}"#).unwrap();
        assert!(st.agent && st.loaded && st.valid);
        assert_eq!(st.expires, Some(1_797_350_400_123));
        assert_eq!(st.hosts.iter().map(|h| h.alias.as_str()).collect::<Vec<_>>(), ["app01", "web01"]);
        assert!(st.connected("app01") && !st.connected("web01"));
        assert_eq!(st.sessions[0].pid, 1234);
        let none = parse_status(r#"{"version":1,"agent":"unreachable","key":{"loaded":false,"valid":false},"hosts":[],"sessions":[]}"#).unwrap();
        assert!(!none.agent && !none.valid && none.expires.is_none() && !none.own_agent);
        let own = parse_status(r#"{"version":1,"agent":"unreachable","agent_kind":"pamssh","key":{"loaded":false,"valid":false},"hosts":[],"sessions":[]}"#).unwrap();
        assert!(own.own_agent && !own.agent && own.rdp.is_empty() && own.signin.is_none());
        let si = parse_status(r#"{"version":1,"agent":"running","key":{},"hosts":[],"sessions":[],"signin":{"active":true,"expires_at":"2026-12-15T16:00:00+00:00"}}"#).unwrap();
        assert_eq!(si.signin, Some(1_797_350_400_000));
        let r = parse_status(r#"{"version":1,"agent":"running","key":{},"hosts":[],"sessions":[],
          "rdp_hosts":[{"alias":"pc42","target":"pc42.example.test","account":"","address":"example.test","connector":"PSM-RDP","workstation":true},{"alias":"bad one","target":"x"}]}"#).unwrap();
        assert_eq!(r.rdp, vec![Rdp { alias: "pc42".into(), target: "pc42.example.test".into(), account: String::new(), workstation: true }]);
        assert!(parse_status("{}").is_none());
        assert!(parse_status("Traceback …").is_none());
    }
    #[test]
    fn alias() {
        assert!(alias_ok("app01.prod"));
        assert!(!alias_ok("a b"));
        assert!(!alias_ok("x&calc"));
        assert!(!alias_ok(""));
    }
}
