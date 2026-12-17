//! Agent Monétisation : l'IA propose des Game Passes et des Developer Products (prix tirés des stats),
//! l'appli les crée sur Roblox par l'API Open Cloud, puis l'agent Économie les branche dans le jeu.
//! API : POST apis.roblox.com/game-passes/v1/... et /developer-products/v2/... en multipart/form-data
//! (permissions game-pass:write et developer-product:write sur la clé).

use crate::ai::{self, AiConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

const PROMPT: &str = "Tu es l'agent MONÉTISATION d'un jeu Roblox. Tu reçois le plan du jeu et ses chiffres. \
    Propose de 3 à 5 offres en Robux qui collent au jeu : des Game Passes (achat unique : VIP, double gain, outil) \
    et des Developer Products (achat répétable : pièces, vie, saut de niveau). \
    Fixe chaque prix d'après les chiffres (peu de visites ou peu de payeurs : prix bas, 25 à 100 ; jeu qui marche : plus haut). \
    Rien qui rende le jeu injouable sans payer. \
    Réponds SEULEMENT un tableau JSON : [{\"pass\": true, \"name\": \"VIP\", \"description\": \"…\", \"price\": 99}] \
    avec pass = true pour un Game Pass, false pour un Developer Product. Nom de 50 caractères max.";

/// Une offre en Robux. `id` est rempli une fois créée sur Roblox.
#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Offer {
    /// true = Game Pass (achat unique), false = Developer Product (répétable).
    pub pass: bool,
    pub name: String,
    pub description: String,
    pub price: u32,
    pub id: Option<u64>,
}

impl Offer {
    pub fn kind(&self) -> &'static str {
        if self.pass { "Game Pass" } else { "Produit" }
    }
}

/// Lit le tableau JSON de l'IA (texte autour toléré).
pub fn parse(text: &str) -> Vec<Offer> {
    let (Some(a), Some(b)) = (text.find('['), text.rfind(']')) else { return vec![] };
    let list: Vec<Offer> = serde_json::from_str(text.get(a..=b).unwrap_or_default()).unwrap_or_default();
    list.into_iter()
        .filter(|o| !o.name.trim().is_empty() && o.price > 0)
        .map(|o| Offer { name: o.name.trim().chars().take(50).collect(), id: None, ..o })
        .collect()
}

/// Demande les offres à l'IA (avec la bascule habituelle entre IA gratuites).
pub fn propose(cfg: &AiConfig, context: &str, facts: &str) -> Result<Vec<Offer>, String> {
    let messages = [json!({ "role": "system", "content": PROMPT }), json!({ "role": "user", "content": format!("{context}\nChiffres du jeu :\n{facts}") })];
    let list = parse(&ai::chat(cfg, &messages)?);
    if list.is_empty() {
        Err("l'IA n'a proposé aucune offre lisible, réessaie.".into())
    } else {
        Ok(list)
    }
}

/// Corps multipart/form-data (l'API refuse le JSON).
fn multipart(boundary: &str, fields: &[(&str, String)]) -> String {
    let mut body = String::new();
    for (k, v) in fields {
        body += &format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n");
    }
    body + &format!("--{boundary}--\r\n")
}

/// Crée l'offre sur Roblox et rend son ID (gamePassId ou productId).
pub fn create(key: &str, universe: u64, o: &Offer) -> Result<u64, String> {
    let (url, field, scope) = if o.pass {
        (format!("https://apis.roblox.com/game-passes/v1/universes/{universe}/game-passes"), "gamePassId", "game-pass:write")
    } else {
        (format!("https://apis.roblox.com/developer-products/v2/universes/{universe}/developer-products"), "productId", "developer-product:write")
    };
    let boundary = "RobloxIAFormBoundary7f3a";
    let body = multipart(
        boundary,
        &[("name", o.name.clone()), ("description", o.description.clone()), ("isForSale", "true".into()), ("price", o.price.to_string())],
    );
    let v: Value = ureq::post(&url)
        .set("x-api-key", key.trim())
        .set("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
        .timeout(Duration::from_secs(20))
        .send_string(&body)
        .map_err(|e| match e {
            ureq::Error::Status(401 | 403, _) => format!("clé refusée : ajoute la permission {scope} sur ce jeu à ta clé"),
            ureq::Error::Status(code, r) => format!("HTTP {code} : {}", r.into_string().unwrap_or_default().chars().take(200).collect::<String>()),
            e => e.to_string(),
        })?
        .into_json()
        .map_err(|e| e.to_string())?;
    v[field].as_u64().ok_or_else(|| format!("réponse sans {field}"))
}

/// Demande à l'agent Économie de brancher les offres créées dans le jeu.
pub fn wiring(offers: &[Offer]) -> String {
    let list: Vec<String> = offers
        .iter()
        .filter_map(|o| o.id.map(|id| format!("{} « {} » ID {id} ({} Robux) : {}", o.kind(), o.name, o.price, o.description)))
        .collect();
    format!(
        "Branche ces offres Robux dans le jeu existant (ne reconstruis pas le reste) : boutons d'achat dans l'interface \
         (MarketplaceService:PromptGamePassPurchase / PromptProductPurchase), effet vérifié côté serveur \
         (UserOwnsGamePassAsync, ProcessReceipt qui rend PurchaseGranted seulement après avoir donné l'objet).\n{}",
        list.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_offers() {
        let r = parse("Voici : [{\"pass\": true, \"name\": \" VIP \", \"description\": \"x2\", \"price\": 99, \"id\": 5}, {\"pass\": false, \"name\": \"100 pièces\", \"price\": 25}, {\"name\": \"\", \"price\": 10}, {\"name\": \"Gratuit\", \"price\": 0}] fin");
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].pass, r[0].name.as_str(), r[0].id), (true, "VIP", None));
        assert_eq!((r[1].kind(), r[1].price), ("Produit", 25));
        assert!(parse("pas de json").is_empty());
    }

    #[test]
    fn wiring_lists_created_only() {
        let o = [Offer { pass: true, name: "VIP".into(), price: 99, id: Some(42), ..Default::default() }, Offer { name: "Pièces".into(), price: 10, ..Default::default() }];
        let w = wiring(&o);
        assert!(w.contains("Game Pass « VIP » ID 42") && !w.contains("Pièces"));
    }

    #[test]
    fn multipart_body() {
        let b = multipart("B", &[("name", "VIP".into())]);
        assert_eq!(b, "--B\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nVIP\r\n--B--\r\n");
    }
}
