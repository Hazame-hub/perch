//! GitLab : lecture seule (jeton `read_api`) des pipelines que j'ai lancés récemment, pour l'île « pipeline ».
//! Ici, seulement la lecture des réponses de l'API v4 ; les appels sont faits par l'interface (fil à part).
use super::comps::{norm_status, Pipeline, Stage};

/// Adresse de base acceptée : https:// seulement, sans barre finale.
pub fn base(url: &str) -> Option<String> {
    let u = url.trim().trim_end_matches('/');
    (u.starts_with("https://") && u.len() > 8 && !u.contains(char::is_whitespace)).then(|| u.to_string())
}

/// GET /api/v4/user → nom d'utilisateur.
pub fn parse_user(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    v["username"].as_str().map(str::to_string)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Project { pub id: i64, pub path: String, pub name: String }

/// GET /api/v4/projects?membership=true&simple=true
pub fn parse_projects(body: &str) -> Vec<Project> {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    v.as_array().map(|a| a.iter().filter_map(|p| Some(Project {
        id: p["id"].as_i64()?,
        path: p["path_with_namespace"].as_str()?.to_string(),
        name: p["name"].as_str().or(p["path"].as_str()).unwrap_or("").to_string(),
    })).collect()).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pl { pub id: i64, pub status: String, pub git_ref: String, pub url: Option<String> }

/// GET /projects/:id/pipelines
pub fn parse_pipelines(body: &str) -> Vec<Pl> {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    v.as_array().map(|a| a.iter().filter_map(|p| Some(Pl {
        id: p["id"].as_i64()?,
        status: norm_status(p["status"].as_str().unwrap_or("")),
        git_ref: p["ref"].as_str().unwrap_or("").to_string(),
        url: p["web_url"].as_str().filter(|u| u.starts_with("https://")).map(str::to_string),
    })).collect()).unwrap_or_default()
}

/// GET /projects/:id/pipelines/:pid/jobs → étapes dans l'ordre d'exécution, statut agrégé par étape.
pub fn parse_stages(body: &str) -> Vec<Stage> {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let mut jobs: Vec<(i64, String, String, bool)> = v.as_array().map(|a| a.iter().filter_map(|j| Some((
        j["id"].as_i64()?, j["stage"].as_str()?.to_string(), norm_status(j["status"].as_str().unwrap_or("")), j["allow_failure"].as_bool().unwrap_or(false),
    ))).collect()).unwrap_or_default();
    jobs.sort_by_key(|j| j.0);
    let mut order: Vec<String> = Vec::new();
    for j in &jobs { if !order.contains(&j.1) { order.push(j.1.clone()); } }
    order.into_iter().map(|name| {
        let js: Vec<_> = jobs.iter().filter(|j| j.1 == name).collect();
        let any = |s: &str| js.iter().any(|j| j.2 == s);
        let status = if js.iter().any(|j| j.2 == "failed" && !j.3) { "failed" }
            else if any("running") { "running" }
            else if js.iter().all(|j| matches!(j.2.as_str(), "success" | "skipped" | "manual") || (j.2 == "failed" && j.3)) { "success" }
            else if any("canceled") { "canceled" }
            else { "pending" };
        Stage { name, status: status.to_string() }
    }).collect()
}

/// Pipeline affiché : « projet · branche ».
pub fn to_pipeline(p: &Project, pl: &Pl, stages: Vec<Stage>) -> Pipeline {
    let short = p.path.rsplit('/').next().unwrap_or(&p.name);
    Pipeline { id: format!("gl:{}", pl.id), name: format!("{short} · {}", pl.git_ref), status: pl.status.clone(), stages, url: pl.url.clone(), source: "gitlab".into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adresse() {
        assert_eq!(base("https://gitlab.example.com/"), Some("https://gitlab.example.com".into()));
        assert!(base("http://gitlab.example.com").is_none());
        assert!(base("").is_none());
    }
    #[test]
    fn lecture() {
        assert_eq!(parse_user(r#"{"id":1,"username":"jdoe"}"#), Some("jdoe".into()));
        let p = parse_projects(r#"[{"id":7,"name":"API","path":"api","path_with_namespace":"team/api"}]"#);
        assert_eq!(p[0].path, "team/api");
        let pl = parse_pipelines(r#"[{"id":99,"status":"running","ref":"main","web_url":"https://gitlab.example.com/team/api/-/pipelines/99"}]"#);
        assert_eq!(pl[0].git_ref, "main");
        // l'API rend les jobs du plus récent au plus ancien
        let st = parse_stages(r#"[
            {"id":5,"stage":"deploy","status":"created"},
            {"id":4,"stage":"test","status":"running"},
            {"id":3,"stage":"test","status":"success"},
            {"id":2,"stage":"lint","status":"failed","allow_failure":true},
            {"id":1,"stage":"build","status":"success"}]"#);
        let names: Vec<_> = st.iter().map(|s| (s.name.as_str(), s.status.as_str())).collect();
        assert_eq!(names, vec![("build", "success"), ("lint", "success"), ("test", "running"), ("deploy", "pending")]);
        let x = to_pipeline(&p[0], &pl[0], st);
        assert_eq!(x.name, "api · main");
        assert!(x.running());
        assert_eq!(x.done(), (2, 4));
        let st = parse_stages(r#"[{"id":2,"stage":"test","status":"failed"},{"id":1,"stage":"build","status":"success"}]"#);
        assert_eq!(st[1].status, "failed");
    }
}
