//! Lanceur : scripts réglés dans la config et dernières commandes PowerShell (historique PSReadLine).
use serde::{Deserialize, Serialize};

/// Script de la config : `{"name": "Déployer", "command": "./deploy.ps1 -Env recette", "cwd": "C:\\projets\\app"}`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Script {
    pub name: String,
    pub command: String,
    /// "powershell" (défaut) ou "cmd".
    #[serde(default, skip_serializing_if = "Option::is_none")] pub shell: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub cwd: Option<String>,
}

/// Dernières commandes de l'historique PSReadLine, la plus récente d'abord, sans doublons.
/// Une ligne qui finit par « ` » continue sur la suivante (commande sur plusieurs lignes).
pub fn recent_commands(history: &str, n: usize) -> Vec<String> {
    let mut cmds: Vec<String> = Vec::new();
    let mut cur = String::new();
    for line in history.lines() {
        if let Some(head) = line.strip_suffix('`') { cur += head; cur.push('\n'); continue; }
        cur += line;
        let c = cur.trim().to_string();
        cur.clear();
        if !c.is_empty() { cmds.push(c); }
    }
    let mut out: Vec<String> = Vec::new();
    for c in cmds.into_iter().rev() {
        if !out.iter().any(|o| o == &c) { out.push(c); }
        if out.len() == n { break; }
    }
    out
}

/// Commande qui mérite une confirmation plus appuyée (suppression, arrêt, force…).
pub fn risky(cmd: &str) -> bool {
    let c = cmd.to_ascii_lowercase();
    ["remove-item", "rm ", "rm\t", "del ", "rmdir", "rd ", "format", "drop ", "delete", "kill", "stop-", "shutdown", "restart-", "--force", " -force", "reset --hard", "push -f", "truncate"]
        .iter().any(|w| c.contains(w) || c.starts_with(w.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn historique() {
        let h = "git status\ncd C:\\app\nGet-ChildItem `\n  -Recurse\ngit status\n\nkubectl get pods\n";
        assert_eq!(recent_commands(h, 10), ["kubectl get pods", "git status", "Get-ChildItem \n  -Recurse", "cd C:\\app"]);
        assert_eq!(recent_commands(h, 2).len(), 2);
        assert!(recent_commands("", 5).is_empty());
    }
    #[test]
    fn commandes_risquees() {
        assert!(risky("Remove-Item -Recurse C:\\tmp"));
        assert!(risky("kubectl delete pod x"));
        assert!(risky("git push -f"));
        assert!(!risky("git status"));
        assert!(!risky("kubectl get pods"));
    }
}
