//! Accès aux API web publiques de Roblox (sans clé) : Creator Store, stats de jeux.
use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Asset {
    pub id: u64,
    pub name: String,
    pub creator: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GameStats {
    pub name: String,
    pub visits: u64,
    pub playing: u64,
    #[serde(rename = "favoritedCount")]
    pub favorites: u64,
    pub updated: String,
}

fn get(url: &str) -> Result<Value, String> {
    ureq::get(url)
        .timeout(std::time::Duration::from_secs(15))
        .call()
        .map_err(|e| format!("Requête Roblox échouée ({url}) : {e}"))?
        .into_json()
        .map_err(|e| format!("Réponse Roblox illisible : {e}"))
}

/// Le tableau `data` présent dans presque toutes les réponses Roblox.
fn data(v: &Value) -> Result<&Vec<Value>, String> {
    v["data"].as_array().ok_or_else(|| "Réponse Roblox inattendue : pas de champ « data »".into())
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn join(ids: &[u64]) -> String {
    ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
}

/// Modèles gratuits du Creator Store (catégorie 10 = Models) : la recherche ne
/// renvoie que des ids, d'où le second appel pour les noms et créateurs.
pub fn search_models(keyword: &str) -> Result<Vec<Asset>, String> {
    let url = format!(
        "https://apis.roblox.com/toolbox-service/v1/marketplace/10?keyword={}&limit=30&includeOnlyVerifiedCreators=false",
        encode(keyword)
    );
    let ids: Vec<u64> = data(&get(&url)?)?.iter().filter_map(|i| i["id"].as_u64()).collect();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let url = format!("https://apis.roblox.com/toolbox-service/v1/items/details?assetIds={}", join(&ids));
    parse_details(&get(&url)?)
}

fn parse_details(v: &Value) -> Result<Vec<Asset>, String> {
    Ok(data(v)?
        .iter()
        .filter_map(|i| {
            Some(Asset {
                id: i["asset"]["id"].as_u64()?,
                name: i["asset"]["name"].as_str()?.to_string(),
                creator: i["creator"]["name"].as_str().unwrap_or("?").to_string(),
            })
        })
        .collect())
}

pub fn game_stats(universe_ids: &[u64]) -> Result<Vec<GameStats>, String> {
    if universe_ids.is_empty() {
        return Ok(vec![]);
    }
    parse_stats(get(&format!("https://games.roblox.com/v1/games?universeIds={}", join(universe_ids)))?)
}

fn parse_stats(v: Value) -> Result<Vec<GameStats>, String> {
    serde_json::from_value::<Vec<GameStats>>(v["data"].clone()).map_err(|e| format!("Stats de jeu illisibles : {e}"))
}

/// Jeux publics de l'utilisateur ; `id` y est déjà l'universeId.
pub fn user_games(user_id: u64) -> Result<Vec<u64>, String> {
    let v = get(&format!("https://games.roblox.com/v2/users/{user_id}/games?limit=50&sortOrder=Asc"))?;
    Ok(data(&v)?.iter().filter_map(|g| g["id"].as_u64()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Formes des réponses d'après la doc et l'usage courant (hôtes Roblox non joignables ici).
    #[test]
    fn parse_reponses() {
        let details: Value = serde_json::from_str(
            r#"{"data":[{"asset":{"id":123,"name":"Arbre","typeId":10},"creator":{"id":1,"name":"Roblox","type":1},"voting":{}}]}"#,
        )
        .unwrap();
        let a = parse_details(&details).unwrap();
        assert_eq!((a[0].id, a[0].name.as_str(), a[0].creator.as_str()), (123, "Arbre", "Roblox"));

        let games: Value = serde_json::from_str(
            r#"{"data":[{"id":13058,"rootPlaceId":1818,"name":"Classic: Crossroads","playing":5,"visits":11000000,"favoritedCount":42,"updated":"2024-01-01T00:00:00Z","maxPlayers":10}]}"#,
        )
        .unwrap();
        let g = parse_stats(games).unwrap();
        assert_eq!((g[0].visits, g[0].favorites), (11000000, 42));
    }
}
