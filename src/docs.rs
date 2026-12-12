//! Doc officielle de Roblox écrite pour les IA, reprise telle quelle :
//! - best-practices.json : ce qui a changé récemment (corrige les connaissances périmées des IA) ;
//! - reference/engine/llms.txt : une ligne par classe de l'API (nom, lien, résumé).
//! Gardée en cache dans %LOCALAPPDATA%\RobloxIA\docs (rechargée chaque semaine),
//! puis on donne à chaque agent seulement les morceaux utiles à sa tâche.

use serde_json::Value;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const BEST: (&str, &str) = ("best-practices.json", "https://create.roblox.com/docs/best-practices.json");
const ENGINE: (&str, &str) = ("engine.txt", "https://create.roblox.com/docs/reference/engine/llms.txt");
/// Taille max des extraits par agent (les IA gratuites ont peu de contexte).
const BUDGET: usize = 3500;

fn cached((file, url): (&str, &str)) -> String {
    let path = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("RobloxIA").join("docs").join(file));
    let fresh = path
        .as_ref()
        .and_then(|p| p.metadata().ok()?.modified().ok())
        .is_some_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < Duration::from_secs(7 * 86400));
    if !fresh {
        let got = ureq::get(url).timeout(Duration::from_secs(30)).call().ok().and_then(|r| r.into_string().ok());
        if let (Some(text), Some(p)) = (got, &path) {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let _ = std::fs::write(p, &text);
            return text;
        }
    }
    // Hors ligne : l'ancienne copie, ou rien.
    path.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default()
}

/// Mots de la tâche en minuscules (pour comparer).
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_lowercase).collect()
}

/// Extraits pour un agent : ses classes de base, celles citées dans la tâche, et les bonnes pratiques liées.
pub fn for_agent(task: &str, base_classes: &[&str]) -> String {
    select(task, base_classes, &cached(BEST), &cached(ENGINE))
}

pub fn select(task: &str, base_classes: &[&str], best: &str, engine: &str) -> String {
    let task_words = words(task);
    let mut out = String::new();

    // Résumés des classes : « - [Part](/docs/...): résumé ».
    let mut classes = vec![];
    for line in engine.lines() {
        let Some(rest) = line.strip_prefix("- [") else { continue };
        let Some((name, after)) = rest.split_once("](") else { continue };
        if !after.contains("/classes/") || classes.iter().any(|(n, _): &(String, String)| n == name) {
            continue;
        }
        let wanted = base_classes.contains(&name) || task_words.contains(&name.to_lowercase());
        if wanted {
            let summary = after.split_once("): ").map(|(_, s)| s).unwrap_or("");
            classes.push((name.to_string(), summary.to_string()));
        }
    }
    if !classes.is_empty() {
        out.push_str("Classes Roblox utiles (doc officielle) :\n");
        for (n, s) in &classes {
            out.push_str(&format!("- {n} : {s}\n"));
        }
    }

    // Bonnes pratiques dont les API ou le nom recoupent la tâche ou les classes.
    let v: Value = serde_json::from_str(best).unwrap_or(Value::Null);
    let mut tips = vec![];
    for f in v["features"].as_array().into_iter().flatten() {
        let apis: Vec<String> = f["apis"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).map(|a| a.split('.').next().unwrap_or(a).to_string()).collect();
        let name_words = words(f["name"].as_str().unwrap_or(""));
        let hit = apis.iter().any(|a| classes.iter().any(|(n, _)| n == a) || task_words.contains(&a.to_lowercase()))
            || name_words.iter().any(|w| task_words.contains(w));
        if hit {
            if let Some(g) = f["guidance"].as_str() {
                tips.push(format!("- {} : {}", f["name"].as_str().unwrap_or("?"), g.chars().take(400).collect::<String>()));
            }
        }
    }
    if !tips.is_empty() {
        out.push_str("Changements récents de Roblox à respecter :\n");
        out.push_str(&tips.join("\n"));
    }
    out.chars().take(BUDGET).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_relevant_bits() {
        let engine = "- [Part](/docs/reference/engine/classes/Part.md): Une pièce.\n\
                      - [RemoteEvent](/docs/reference/engine/classes/RemoteEvent.md): Message client-serveur.\n\
                      - [Sound](/docs/reference/engine/classes/Sound.md): Un son.\n\
                      - [Vector3](/docs/reference/engine/datatypes/Vector3.md): Un vecteur.";
        let best = r#"{"features":[{"name":"Text chat","apis":["TextChatService"],"guidance":"Utilise TextChatService."},
                                    {"name":"Remote limits","apis":["RemoteEvent.FireServer"],"guidance":"Limite les appels."}]}"#;
        let s = select("un jeu avec un sound de pièce", &["Part", "RemoteEvent"], best, engine);
        assert!(s.contains("- Part : Une pièce."));
        assert!(s.contains("- Sound : Un son."), "classe citée dans la tâche");
        assert!(!s.contains("Vector3"), "seulement les classes");
        assert!(s.contains("Limite les appels."));
        assert!(!s.contains("TextChatService"));
        assert_eq!(select("rien", &[], "", ""), "");
    }

    /// Avec la vraie doc : `cargo test live_docs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_docs() {
        let s = for_agent("des pièces à ramasser et un compteur de score", &["Part", "ScreenGui", "RemoteEvent", "Players"]);
        println!("{s}");
        assert!(s.contains("ScreenGui"));
    }
}
