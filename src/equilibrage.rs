//! Agent Équilibrage : lit les stats du jeu (visites, temps de jeu, départs, revenus)
//! et propose des réglages chiffrés (difficulté, prix, récompenses). Il ne touche pas à Studio :
//! chaque proposition peut être confiée aux agents depuis la page Mes jeux.

use crate::ai::{self, AiConfig};
use crate::roblox::{fmt_num, GameStats, Series, METRICS};
use serde_json::json;

const PROMPT: &str = "Tu es l'agent ÉQUILIBRAGE d'un jeu Roblox. Tu reçois le plan du jeu et ses chiffres. \
    Repère ce qui cloche (les joueurs partent vite, ne reviennent pas, n'achètent rien, jeu trop dur ou trop facile) \
    et propose de 3 à 5 réglages concrets : difficulté, prix, récompenses, rythme. \
    Chaque réglage tient sur UNE ligne qui commence par « - » : quoi changer, de combien, et le chiffre qui le justifie. \
    Pas de code, pas d'introduction. Si les chiffres sont trop maigres pour conclure, dis-le en une ligne « - ».";

/// Moyenne d'une série, ou None si elle est vide.
fn avg(s: &Series) -> Option<f64> {
    (!s.is_empty()).then(|| s.iter().map(|p| p.1).sum::<f64>() / s.len() as f64)
}

/// Les chiffres du jeu, en texte pour l'IA.
pub fn facts(s: &GameStats, analytics: Option<&[Series]>) -> String {
    let mut t = format!(
        "Visites totales : {}\nJoueurs en ce moment : {}\nFavoris : {}\nJ'aime : {}\n",
        fmt_num(s.visits),
        fmt_num(s.playing),
        fmt_num(s.favorites),
        s.like_percent().map(|p| format!("{p} % ({} votes)", fmt_num(s.up + s.down))).unwrap_or("pas de vote".into()),
    );
    match analytics {
        Some(series) => {
            t += "Moyennes sur 30 jours :\n";
            for ((_, label), serie) in METRICS.iter().zip(series) {
                if let Some(v) = avg(serie) {
                    t += &format!("- {label} : {v:.2}\n");
                }
            }
        }
        None => t += "Pas de stats avancées (temps de jeu, rétention) : clé Analytics absente.\n",
    }
    t
}

/// Garde les lignes « - … » (ou « 1. … ») de la réponse.
pub fn parse(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter_map(|l| {
            let rest = l.strip_prefix(['-', '•', '*']).or_else(|| l.split_once(['.', ')']).filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).map(|(_, r)| r))?;
            let rest = rest.trim().trim_matches('*').trim();
            (!rest.is_empty()).then(|| rest.to_string())
        })
        .collect()
}

/// Demande les réglages à l'IA (avec la bascule habituelle entre IA gratuites).
pub fn advise(cfg: &AiConfig, context: &str, facts: &str) -> Result<Vec<String>, String> {
    let messages = [json!({ "role": "system", "content": PROMPT }), json!({ "role": "user", "content": format!("{context}\nChiffres du jeu :\n{facts}") })];
    let list = parse(&ai::chat(cfg, &messages)?);
    if list.is_empty() {
        Err("l'IA n'a proposé aucun réglage, réessaie.".into())
    } else {
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lines() {
        let r = parse("Voici :\n- Baisser le prix de l'épée de 100 à 60\n2. **Ajouter un checkpoint au niveau 3**\n-   \ntexte libre");
        assert_eq!(r, vec!["Baisser le prix de l'épée de 100 à 60", "Ajouter un checkpoint au niveau 3"]);
    }

    #[test]
    fn facts_text() {
        let s = GameStats { visits: 1200, up: 3, down: 1, ..Default::default() };
        let f = facts(&s, Some(&[vec![("d".into(), 10.0), ("e".into(), 20.0)]]));
        assert!(f.contains("75 %") && f.contains("Joueurs par jour : 15.00"));
        assert!(facts(&s, None).contains("clé Analytics absente"));
    }
}
