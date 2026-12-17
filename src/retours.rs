//! Agent Retours des joueurs : lit les avis exportés du Creator Dashboard (fichier CSV)
//! et les badges du jeu (qui les gagne, lesquels presque personne), puis transforme
//! les plaintes en tâches courtes pour les agents. Il ne touche pas à Studio.
//!
//! Roblox n'a pas d'API pour lire les avis : on les prend dans l'export CSV
//! (Creator Dashboard > le jeu > Retours > Exporter). Les badges, eux, sont publics.

use crate::ai::{self, AiConfig, AGENTS};
use crate::roblox::{fmt_num, GameStats};
use serde_json::{json, Value};
use std::time::Duration;

/// Avis au plus envoyés à l'IA (les négatifs d'abord).
const MAX_AVIS: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Avis {
    /// true = pouce levé, false = pouce baissé, None = inconnu.
    pub positif: Option<bool>,
    pub commentaire: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub name: String,
    pub awarded: u64,
    /// Part des joueurs qui l'ont gagné (en %).
    pub win_rate: f64,
}

/// Lit l'export CSV des retours. Les colonnes sont trouvées par leur nom
/// (commentaire / comment, note / rating / vote), en anglais ou en français.
pub fn parse_csv(text: &str) -> Result<Vec<Avis>, String> {
    let mut r = csv::ReaderBuilder::new().flexible(true).from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let headers: Vec<String> = r.headers().map_err(|e| e.to_string())?.iter().map(str::to_lowercase).collect();
    let col = |names: &[&str]| headers.iter().position(|h| names.iter().any(|n| h.contains(n)));
    let comment = col(&["comment", "feedback", "avis"]).ok_or("pas de colonne « commentaire » dans ce fichier : est-ce bien l'export des retours ?")?;
    let rating = col(&["rating", "vote", "note", "évaluation", "evaluation"]);
    let mut out = vec![];
    for row in r.records() {
        let row = row.map_err(|e| e.to_string())?;
        let commentaire = row.get(comment).unwrap_or("").trim().to_string();
        if commentaire.is_empty() {
            continue;
        }
        let positif = rating.and_then(|i| row.get(i)).map(str::to_lowercase).and_then(|v| {
            // Le négatif d'abord : « dislike » contient « like ».
            if ["down", "dislike", "négati", "negati", "contre", "0", "👎"].iter().any(|k| v.contains(k)) {
                Some(false)
            } else if ["up", "like", "positi", "pour", "1", "👍"].iter().any(|k| v.contains(k)) {
                Some(true)
            } else {
                None
            }
        });
        out.push(Avis { positif, commentaire });
    }
    Ok(out)
}

/// Badges publics du jeu (API badges.roblox.com, sans compte).
pub fn badges(universe: u64) -> Result<Vec<Badge>, String> {
    let v: Value = ureq::get(&format!("https://badges.roblox.com/v1/universes/{universe}/badges?limit=100&sortOrder=Asc"))
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    Ok(parse_badges(&v))
}

pub fn parse_badges(v: &Value) -> Vec<Badge> {
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["enabled"].as_bool() != Some(false))
        .filter_map(|b| {
            Some(Badge {
                name: b["displayName"].as_str().or(b["name"].as_str())?.to_string(),
                awarded: b["statistics"]["awardedCount"].as_u64().unwrap_or(0),
                win_rate: b["statistics"]["winRatePercentage"].as_f64().unwrap_or(0.0),
            })
        })
        .collect()
}

/// Ce que l'IA reçoit : votes, badges (du plus rare au plus gagné) et avis (négatifs d'abord).
pub fn facts(stats: Option<&GameStats>, badges: &[Badge], avis: &[Avis]) -> String {
    let mut t = String::new();
    if let Some(s) = stats {
        t += &format!("Votes : {} pour, {} contre. Visites : {}.\n", fmt_num(s.up), fmt_num(s.down), fmt_num(s.visits));
    }
    if !badges.is_empty() {
        let mut b = badges.to_vec();
        b.sort_by(|x, y| x.win_rate.total_cmp(&y.win_rate));
        t += "Badges (part des joueurs qui l'ont) :\n";
        for x in &b {
            t += &format!("- {} : {:.1} % ({} joueurs)\n", x.name, x.win_rate, fmt_num(x.awarded));
        }
    }
    if avis.is_empty() {
        t += "Aucun avis écrit fourni.\n";
    } else {
        let mut a: Vec<&Avis> = avis.iter().collect();
        a.sort_by_key(|x| x.positif.unwrap_or(true));
        let neg = avis.iter().filter(|x| x.positif == Some(false)).count();
        t += &format!("{} avis écrits, dont {neg} négatifs :\n", avis.len());
        for x in a.iter().take(MAX_AVIS) {
            let signe = match x.positif {
                Some(true) => "👍",
                Some(false) => "👎",
                None => "•",
            };
            t += &format!("{signe} {}\n", x.commentaire.chars().take(300).collect::<String>());
        }
    }
    t
}

fn prompt() -> String {
    let agents: Vec<&str> = AGENTS.iter().map(|a| a.name).collect();
    format!(
        "Tu es l'agent RETOURS DES JOUEURS d'un jeu Roblox. Tu reçois le plan du jeu, ses votes, ses badges et les avis des joueurs. \
        Regroupe les plaintes qui reviennent (bug, trop dur, ennuyeux, perdu, lag…) et un badge que presque personne n'obtient \
        (joueurs bloqués avant). Écris de 3 à 6 tâches, les plus demandées d'abord. \
        Chaque tâche tient sur UNE ligne qui commence par « - », sous la forme « Agent : ce qu'il faut changer (pourquoi : la plainte ou le chiffre) ». \
        Agent est l'un de : {}. Pas de code, pas d'introduction. Si les retours sont trop maigres, dis-le en une ligne « - ».",
        agents.join(", ")
    )
}

/// Tout le travail : lit le CSV (s'il y en a un), les badges (si le jeu est publié), puis demande les tâches à l'IA.
pub fn analyse(cfg: &AiConfig, context: &str, stats: Option<&GameStats>, csv: Option<&std::path::Path>) -> Result<Vec<String>, String> {
    let avis = match csv {
        Some(p) => parse_csv(&std::fs::read_to_string(p).map_err(|e| format!("lecture de {} : {e}", p.display()))?)?,
        None => vec![],
    };
    // Badges facultatifs : sans eux on travaille avec les avis seuls.
    let badges = stats.and_then(|s| badges(s.universe_id).ok()).unwrap_or_default();
    if avis.is_empty() && badges.is_empty() {
        return Err("rien à lire : glisse l'export CSV des retours (Creator Dashboard > Retours > Exporter) sur cette page.".into());
    }
    let messages = [
        json!({ "role": "system", "content": prompt() }),
        json!({ "role": "user", "content": format!("{context}\nRetours du jeu :\n{}", facts(stats, &badges, &avis)) }),
    ];
    let list = crate::equilibrage::parse(&ai::chat(cfg, &messages)?);
    if list.is_empty() {
        Err("l'IA n'a proposé aucune tâche, réessaie.".into())
    } else {
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_csv() {
        let a = parse_csv("\u{feff}Date,Rating,Device,Platform,Comment\n2026-12-01,Upvote,Phone,iOS,super jeu\n2026-12-02,Downvote,Computer,Windows,\"trop dur, niveau 3\"\n2026-12-03,Downvote,Phone,Android,\n").unwrap();
        assert_eq!(a.len(), 2);
        assert_eq!(a[1], Avis { positif: Some(false), commentaire: "trop dur, niveau 3".into() });
        assert_eq!(a[0].positif, Some(true));
        assert!(parse_csv("a,b\n1,2\n").is_err());
    }

    #[test]
    fn reads_badges_and_facts() {
        let v = json!({"data":[
            {"name":"Fin","displayName":"Fin du jeu","enabled":true,"statistics":{"awardedCount":12,"winRatePercentage":0.4}},
            {"name":"Bienvenue","enabled":true,"statistics":{"awardedCount":3000,"winRatePercentage":95.0}},
            {"name":"Vieux","enabled":false,"statistics":{}}]});
        let b = parse_badges(&v);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].name, "Fin du jeu");
        let avis = [Avis { positif: Some(true), commentaire: "bien".into() }, Avis { positif: Some(false), commentaire: "ça lag".into() }];
        let f = facts(None, &b, &avis);
        // Badge rare d'abord, avis négatif d'abord.
        assert!(f.find("Fin du jeu").unwrap() < f.find("Bienvenue").unwrap());
        assert!(f.find("ça lag").unwrap() < f.find("bien\n").unwrap());
        assert!(f.contains("2 avis écrits, dont 1 négatifs"));
    }
}
