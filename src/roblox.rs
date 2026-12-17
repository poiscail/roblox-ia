//! API publiques de Roblox (sans compte) : recherche dans le Creator Store et stats des jeux.

use serde_json::Value;
use std::time::Duration;

/// Catégories du Creator Store (identifiants de l'API toolbox).
pub const CATEGORIES: [(&str, u32); 4] = [("Modèles", 10), ("Meshes", 40), ("Images", 13), ("Plugins", 38)];

#[derive(Clone, Debug)]
pub struct Asset {
    pub id: u64,
    pub name: String,
    pub creator: String,
    pub verified: bool,
    pub up_percent: Option<i64>,
    pub votes: i64,
    pub free: bool,
    pub has_scripts: bool,
    /// Adresse de la miniature (150×150).
    pub thumb: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GameStats {
    pub name: String,
    pub universe_id: u64,
    pub place_id: u64,
    pub visits: u64,
    pub playing: u64,
    pub favorites: u64,
    pub up: u64,
    pub down: u64,
    pub created: String,
    pub updated: String,
    pub icon: Option<String>,
    pub description: String,
}

impl GameStats {
    pub fn like_percent(&self) -> Option<u64> {
        let total = self.up + self.down;
        (total > 0).then(|| self.up * 100 / total)
    }
}

fn get(url: &str) -> Result<Value, String> {
    ureq::get(url)
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())
}

pub fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn search(keyword: &str, category: u32) -> Result<Vec<Asset>, String> {
    let list = get(&format!(
        "https://apis.roblox.com/toolbox-service/v1/marketplace/{category}?keyword={}&limit=30",
        url_encode(keyword)
    ))?;
    let ids: Vec<String> = list["data"].as_array().into_iter().flatten().filter_map(|d| d["id"].as_u64()).map(|i| i.to_string()).collect();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let details = get(&format!("https://apis.roblox.com/toolbox-service/v1/items/details?assetIds={}", ids.join(",")))?;
    let mut assets = parse_assets(&details);
    // Miniatures : facultatives, la liste s'affiche même si cet appel échoue.
    if let Ok(t) = get(&format!("https://thumbnails.roblox.com/v1/assets?assetIds={}&size=150x150&format=Png", ids.join(","))) {
        for a in &mut assets {
            a.thumb = thumb_for(&t, a.id);
        }
    }
    Ok(assets)
}

/// URL de l'image d'un objet dans une réponse de thumbnails.roblox.com.
pub fn thumb_for(v: &Value, id: u64) -> Option<String> {
    v["data"].as_array()?.iter().find(|d| d["targetId"].as_u64() == Some(id))?["imageUrl"].as_str().map(str::to_string)
}

pub fn parse_assets(v: &Value) -> Vec<Asset> {
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            Some(Asset {
                id: d["asset"]["id"].as_u64()?,
                name: d["asset"]["name"].as_str().unwrap_or("?").to_string(),
                creator: d["creator"]["name"].as_str().unwrap_or("?").to_string(),
                verified: d["creator"]["isVerifiedCreator"].as_bool().unwrap_or(false),
                up_percent: d["voting"]["upVotePercent"].as_i64(),
                votes: d["voting"]["voteCount"].as_i64().unwrap_or(0),
                free: d["fiatProduct"]["isFree"].as_bool().unwrap_or(true),
                has_scripts: d["asset"]["hasScripts"].as_bool().unwrap_or(false),
                thumb: None,
            })
        })
        .collect()
}

/// Jeux publics d'un utilisateur Roblox : (nom, ID de place).
pub fn user_games(user_id: u64) -> Result<Vec<(String, u64)>, String> {
    let v = get(&format!("https://games.roblox.com/v2/users/{user_id}/games?limit=50&sortOrder=Asc"))?;
    Ok(parse_user_games(&v))
}

pub fn parse_user_games(v: &Value) -> Vec<(String, u64)> {
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| Some((g["name"].as_str()?.to_string(), g["rootPlace"]["id"].as_u64()?)))
        .collect()
}

/// `id` peut être un ID de place (celui de l'URL du jeu) ou un ID d'univers.
pub fn game_stats(id: u64) -> Result<GameStats, String> {
    let universe = get(&format!("https://apis.roblox.com/universes/v1/places/{id}/universe"))
        .ok()
        .and_then(|v| v["universeId"].as_u64())
        .unwrap_or(id);
    let games = get(&format!("https://games.roblox.com/v1/games?universeIds={universe}"))?;
    let votes = get(&format!("https://games.roblox.com/v1/games/votes?universeIds={universe}")).unwrap_or(Value::Null);
    let mut stats = parse_stats(&games, &votes).ok_or_else(|| format!("aucun jeu trouvé pour l'ID {id} (jeu privé ou ID faux ?)"))?;
    if let Ok(t) = get(&format!("https://thumbnails.roblox.com/v1/games/icons?universeIds={universe}&size=150x150&format=Png")) {
        stats.icon = thumb_for(&t, universe);
    }
    Ok(stats)
}

pub fn parse_stats(games: &Value, votes: &Value) -> Option<GameStats> {
    let g = &games["data"][0];
    let date = |k: &str| g[k].as_str().unwrap_or("").chars().take(10).collect::<String>();
    Some(GameStats {
        universe_id: g["id"].as_u64()?,
        name: g["name"].as_str().unwrap_or("?").to_string(),
        place_id: g["rootPlaceId"].as_u64().unwrap_or(0),
        visits: g["visits"].as_u64().unwrap_or(0),
        playing: g["playing"].as_u64().unwrap_or(0),
        favorites: g["favoritedCount"].as_u64().unwrap_or(0),
        up: votes["data"][0]["upVotes"].as_u64().unwrap_or(0),
        down: votes["data"][0]["downVotes"].as_u64().unwrap_or(0),
        created: date("created"),
        updated: date("updated"),
        icon: None,
        description: g["description"].as_str().unwrap_or("").to_string(),
    })
}

/// Métriques demandées à l'API Analytics : (nom API, libellé).
pub const METRICS: [(&str, &str); 6] = [
    ("DailyActiveUsers", "Joueurs par jour"),
    ("ForwardD1Retention", "Reviennent le lendemain"),
    ("ForwardD7Retention", "Reviennent 7 jours après"),
    ("DailyRevenue", "Robux gagnés par jour"),
    ("AverageSessionLengthMinutes", "Minutes par partie"),
    ("PayingUsersCVR", "Part des joueurs qui achètent"),
];

/// Une série : (jour AAAA-MM-JJ, valeur).
pub type Series = Vec<(String, f64)>;

/// API Analytics d'Open Cloud : une métrique par jour sur les `days` derniers jours.
/// Clé API avec la permission universe.analytics:read sur ce jeu.
pub fn analytics(key: &str, universe: u64, metric: &str, days: u64) -> Result<Series, String> {
    let today = days_since_epoch();
    let body = serde_json::json!({
        "metric": metric,
        "granularity": "OneDay",
        "startTime": format!("{}T00:00:00Z", civil_date(today.saturating_sub(days))),
        "endTime": format!("{}T00:00:00Z", civil_date(today)),
    });
    let call = |req: ureq::Request| req.set("x-api-key", key.trim()).timeout(Duration::from_secs(20));
    let mut v: Value = call(ureq::post(&format!("https://apis.roblox.com/analytics-query-api/v1/universes/{universe}/metrics")))
        .send_json(body)
        .map_err(|e| match e {
            ureq::Error::Status(401, _) => "clé refusée (401) : vérifie la clé et sa permission universe.analytics:read sur ce jeu".to_string(),
            ureq::Error::Status(code, r) => format!("HTTP {code} : {}", r.into_string().unwrap_or_default().chars().take(200).collect::<String>()),
            e => e.to_string(),
        })?
        .into_json()
        .map_err(|e| e.to_string())?;
    // Calcul pas encore prêt (202) : on redemande l'opération quelques fois.
    for _ in 0..10 {
        if v["done"].as_bool() != Some(false) {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
        let path = v["path"].as_str().unwrap_or_default().to_string();
        v = call(ureq::get(&format!("https://apis.roblox.com/analytics-query-api/{path}"))).call().map_err(|e| e.to_string())?.into_json().map_err(|e| e.to_string())?;
    }
    parse_analytics(&v)
}

pub fn parse_analytics(v: &Value) -> Result<Series, String> {
    if let Some(msg) = v["error"]["message"].as_str() {
        return Err(msg.to_string());
    }
    if v["done"].as_bool() == Some(false) {
        return Err("Roblox calcule encore ces chiffres, réessaie dans un moment".into());
    }
    Ok(v["response"]["values"][0]["dataPoints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p["time"].as_str()?.chars().take(10).collect(), p["value"].as_f64()?)))
        .collect())
}

fn days_since_epoch() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 86400).unwrap_or(0)
}

/// Jour n depuis 1970 -> "AAAA-MM-JJ" (algorithme « civil_from_days » de Howard Hinnant).
pub fn civil_date(n: u64) -> String {
    let z = n as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// 1234567 -> "1 234 567"
pub fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn helpers() {
        assert_eq!(fmt_num(1234567), "1 234 567");
        assert_eq!(fmt_num(12), "12");
        assert_eq!(url_encode("arbre rouge"), "arbre%20rouge");
    }

    #[test]
    fn parses_api_json() {
        let a = parse_assets(&json!({"data":[{"asset":{"id":5,"name":"Tree","hasScripts":false},
            "creator":{"name":"Bob","isVerifiedCreator":true},"voting":{"upVotePercent":95,"voteCount":7000},
            "fiatProduct":{"isFree":true}}]}));
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].id, a[0].up_percent, a[0].free), (5, Some(95), true));

        let s = parse_stats(
            &json!({"data":[{"id":1,"rootPlaceId":2,"name":"Jeu","visits":100,"playing":3,"favoritedCount":4,
                "created":"2020-04-21T02:15:38Z","updated":"2026-12-12T03:06:33Z"}]}),
            &json!({"data":[{"upVotes":90,"downVotes":10}]}),
        )
        .unwrap();
        assert_eq!((s.visits, s.like_percent(), s.created.as_str()), (100, Some(90), "2020-04-21"));
        assert!(parse_stats(&json!({"data":[]}), &Value::Null).is_none());

        let t = json!({"data":[{"targetId":7,"imageUrl":"https://x/7.png"}]});
        assert_eq!(thumb_for(&t, 7).as_deref(), Some("https://x/7.png"));
        assert_eq!(thumb_for(&t, 8), None);

        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(20_434), "2025-12-12");
        // Forme de réponse de la doc Analytics (opération terminée tout de suite).
        let ok = json!({"path": "v1/universes/1/operations/metrics/x", "done": true,
            "response": {"values": [{"breakdowns": [], "dataPoints": [
                {"time": "2026-01-01T00:00:00Z", "value": 120}, {"time": "2026-01-02T00:00:00Z", "value": 98.5}]}]}});
        assert_eq!(parse_analytics(&ok).unwrap(), vec![("2026-01-01".to_string(), 120.0), ("2026-01-02".to_string(), 98.5)]);
        assert!(parse_analytics(&json!({"done": true, "error": {"code": 2001, "message": "bad"}})).is_err());
        assert!(parse_analytics(&json!({"done": false, "path": "p"})).is_err());

        let g = parse_user_games(&json!({"data":[{"id":1,"name":"Chaos Canyon","rootPlace":{"id":14403}}]}));
        assert_eq!(g, vec![("Chaos Canyon".to_string(), 14403)]);
    }

    /// En vrai sur internet : `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn live_api() {
        let a = search("tree", 10).unwrap();
        assert!(a.iter().any(|a| a.thumb.is_some()));
        let s = game_stats(4924922222).unwrap();
        assert!(s.visits > 0 && s.icon.is_some(), "{s:?}");
        assert!(!user_games(1).unwrap().is_empty());
    }
}
