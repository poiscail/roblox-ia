//! Images de référence : on glisse la capture d'un jeu qu'on aime, une IA qui voit les images
//! en tire le style (couleurs, matériaux, ambiance, interface). Ce style rejoint la mémoire du jeu :
//! le chef et les agents Map et Interface le reçoivent à chaque demande.
//!
//! Les images passent au format OpenAI (`image_url` en data URI base64), que Gemini, Groq et
//! OpenRouter acceptent. Pollinations sans clé n'a pas de modèle qui voit : il faut une clé gratuite.

use crate::ai::{candidates, chat_once, AiConfig};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Reference {
    /// Copie réduite de l'image (JPEG) dans %APPDATA%\RobloxIA\references.
    pub file: String,
    /// Style tiré par l'IA, modifiable à la main.
    pub style: String,
}

/// Modèle qui voit les images, pour chaque service (nom du preset de ai::PRESETS).
const VISION: [(&str, &str); 4] = [
    ("Gemini", "gemini-2.5-flash"),
    ("Groq", "qwen/qwen3.8-27b"),
    ("OpenRouter", "google/gemma-4-31b-it:free"),
    ("Z.ai", "glm-4.6v-flash"),
];

const PROMPT: &str = "Cette image est une capture d'un jeu que le créateur aime. Décris son STYLE pour qu'on le \
    reproduise dans un jeu Roblox, en français, 8 lignes au plus, une idée par ligne : \
    couleurs principales (codes hex), matériaux Roblox qui conviennent (Plastic, SmoothPlastic, Neon, Wood, Grass…), \
    éclairage et ambiance (heure, brouillard, contraste), formes du décor (arrondies, cubiques, réalistes, cartoon), \
    style de l'interface s'il y en a une (couleurs, coins arrondis, police, place des boutons). \
    Ne décris pas l'histoire ni les personnages, seulement le style visuel.";

/// Côté le plus long de l'image envoyée : assez pour le style, léger pour les offres gratuites.
const MAX_SIDE: u32 = 1024;

fn dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("RobloxIA").join("references")
}

/// Les services qui voient les images, avec la clé de l'utilisateur, dans l'ordre de la bascule.
pub fn vision_candidates(cfg: &AiConfig) -> Vec<AiConfig> {
    candidates(cfg)
        .into_iter()
        .filter(|c| !c.key.trim().is_empty())
        .filter_map(|c| {
            let preset = crate::ai::PRESETS.iter().find(|p| p.url == c.url)?;
            let model = VISION.iter().find(|(n, _)| *n == preset.name)?.1;
            Some(AiConfig { model: model.into(), ..c })
        })
        .collect()
}

/// Réduit l'image et la réencode en JPEG (formats lus : PNG, JPEG).
pub fn shrink(path: &Path) -> Result<Vec<u8>, String> {
    let img = image::open(path).map_err(|e| format!("image illisible ({}) : {e}", path.display()))?;
    let img = if img.width().max(img.height()) > MAX_SIDE { img.thumbnail(MAX_SIDE, MAX_SIDE) } else { img };
    let mut out = std::io::Cursor::new(vec![]);
    img.to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Garde une copie réduite de l'image et demande son style à une IA qui voit.
pub fn add(cfg: &AiConfig, path: &Path) -> Result<Reference, String> {
    let jpeg = shrink(path)?;
    let style = describe(cfg, &jpeg)?;
    let dir = dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{}.jpg", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)));
    std::fs::write(&file, &jpeg).map_err(|e| e.to_string())?;
    Ok(Reference { file: file.display().to_string(), style })
}

/// Le style de l'image (JPEG), par la première IA qui voit et qui répond.
pub fn describe(cfg: &AiConfig, jpeg: &[u8]) -> Result<String, String> {
    let list = vision_candidates(cfg);
    if list.is_empty() {
        return Err("aucune IA qui voit les images : ajoute une clé gratuite Gemini ou Groq dans Réglages".into());
    }
    let url = format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg));
    let messages = [json!({ "role": "user", "content": [
        { "type": "text", "text": PROMPT },
        { "type": "image_url", "image_url": { "url": url } },
    ]})];
    let mut errors = vec![];
    for c in &list {
        match chat_once(c, &messages) {
            Ok(t) => return Ok(t.trim().to_string()),
            Err(e) => errors.push(format!("{} : {e}", crate::short_host(&c.url))),
        }
    }
    Err(errors.join(" | "))
}

/// Le style visé, pour le chef et les agents (vide sans image).
pub fn context(refs: &[Reference]) -> String {
    let styles: Vec<&str> = refs.iter().map(|r| r.style.trim()).filter(|s| !s.is_empty()).collect();
    if styles.is_empty() {
        return String::new();
    }
    format!(
        "Style visé (tiré des images de référence du créateur, à suivre pour la map et l'interface) :\n{}\n",
        styles.iter().map(|s| format!("- {}", s.replace('\n', "\n  "))).collect::<Vec<_>>().join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn only_services_that_see_with_a_key() {
        // Pollinations seul (sans clé) : personne ne voit les images.
        assert!(vision_candidates(&AiConfig::default()).is_empty());
        let mut cfg = AiConfig::default();
        cfg.keys = BTreeMap::from([("Groq".to_string(), "k1".to_string()), ("Cerebras".to_string(), "k2".to_string())]);
        let list = vision_candidates(&cfg);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].model.as_str(), list[0].key.as_str()), ("qwen/qwen3.8-27b", "k1"));
    }

    #[test]
    fn shrinks_big_images() {
        let p = std::env::temp_dir().join("robloxia-ref-test.png");
        image::RgbImage::from_pixel(3000, 1500, image::Rgb([30, 140, 220])).save(&p).unwrap();
        let jpeg = shrink(&p).unwrap();
        let img = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((img.width(), img.height()), (1024, 512));
        assert!(shrink(Path::new("/pas/la.png")).is_err());
    }

    #[test]
    fn style_goes_to_context() {
        assert_eq!(context(&[]), "");
        let refs = [Reference { file: "a.jpg".into(), style: "Couleurs : #FF8800\nNeon".into() }, Reference::default()];
        let c = context(&refs);
        assert!(c.starts_with("Style visé") && c.contains("- Couleurs : #FF8800\n  Neon"), "{c}");
    }

    /// Vrai appel : `GEMINI_KEY=… cargo test live_vision -- --ignored`.
    #[test]
    #[ignore]
    fn live_vision() {
        let mut cfg = AiConfig::default();
        cfg.keys.insert("Gemini".into(), std::env::var("GEMINI_KEY").unwrap());
        let p = std::env::temp_dir().join("robloxia-ref-live.png");
        image::RgbImage::from_fn(400, 300, |x, _| if x < 200 { image::Rgb([255, 120, 0]) } else { image::Rgb([20, 20, 60]) }).save(&p).unwrap();
        let style = describe(&cfg, &shrink(&p).unwrap()).unwrap();
        assert!(!style.is_empty());
    }
}
