// Mises à jour automatiques depuis les releases GitHub (dépôt privé poiscail/roblox-ia).
// On télécharge l'installateur Inno Setup joint à la release et on le lance en mode silencieux.

use std::io::Read;

/// Version de l'exe : fixée par la CI depuis le tag (BRICKMIND_VERSION), sinon celle de Cargo.toml.
pub const VERSION: &str = match option_env!("BRICKMIND_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

const API: &str = "https://api.github.com/repos/poiscail/roblox-ia/releases/latest";
const ASSET: &str = "Brickmind-Setup.exe";
const TAILLE_MAX: u64 = 300 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    /// URL API de l'asset (…/releases/assets/<id>).
    pub asset_url: String,
}

fn requete(url: &str, accept: &str, token: &str) -> ureq::Request {
    let r = ureq::get(url)
        .set("User-Agent", "Brickmind")
        .set("Accept", accept);
    if token.trim().is_empty() {
        r
    } else {
        r.set("Authorization", &format!("Bearer {}", token.trim()))
    }
}

/// Erreur HTTP lisible en français.
fn erreur(e: ureq::Error, token: &str) -> String {
    match e {
        ureq::Error::Status(404, _) if token.trim().is_empty() => {
            "Dépôt privé : ajoute un jeton GitHub (lecture du dépôt) dans Réglages pour vérifier les mises à jour.".into()
        }
        ureq::Error::Status(404, _) => "Aucune release trouvée (ou le jeton GitHub n'a pas accès au dépôt).".into(),
        ureq::Error::Status(401, _) => "Jeton GitHub invalide ou expiré (Réglages).".into(),
        ureq::Error::Status(403, _) => "GitHub refuse l'accès (jeton sans droits ou limite atteinte).".into(),
        ureq::Error::Status(c, _) => format!("GitHub a répondu {c}."),
        ureq::Error::Transport(t) => format!("Réseau : {t}"),
    }
}

/// Dernière release si elle est plus récente que la version installée.
pub fn latest(token: &str) -> Result<Option<Release>, String> {
    let v: serde_json::Value = requete(API, "application/vnd.github+json", token)
        .call()
        .map_err(|e| erreur(e, token))?
        .into_json()
        .map_err(|e| format!("Réponse GitHub illisible : {e}"))?;
    Ok(parse_release(&v).filter(|r| newer(&r.version, VERSION)))
}

/// Extrait version, notes et asset de la réponse JSON (None si incomplète).
pub fn parse_release(v: &serde_json::Value) -> Option<Release> {
    let version = v["tag_name"].as_str()?.trim().trim_start_matches(['v', 'V']).to_string();
    if !version.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let asset_url = v["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"].as_str() == Some(ASSET))?["url"]
        .as_str()?
        .to_string();
    let notes = v["body"].as_str().unwrap_or("").to_string();
    Some(Release { version, notes, asset_url })
}

/// Découpe « v1.2.3-beta » en [1, 2, 3] (parties non numériques = 0).
fn parties(s: &str) -> [u64; 3] {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let s = s.split(['-', '+']).next().unwrap_or("");
    let mut out = [0; 3];
    for (o, p) in out.iter_mut().zip(s.split('.')) {
        let chiffres: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
        *o = chiffres.parse().unwrap_or(0);
    }
    out
}

/// Vrai si `a` est strictement plus récente que `b`.
pub fn newer(a: &str, b: &str) -> bool {
    parties(a) > parties(b)
}

/// Télécharge l'installateur et le lance en silencieux, sans attendre. L'appelant ferme l'appli ensuite.
pub fn download_and_install(rel: &Release, token: &str) -> Result<(), String> {
    // ureq suit la redirection vers le stockage GitHub (sans renvoyer l'en-tête Authorization).
    let rep = requete(&rel.asset_url, "application/octet-stream", token)
        .call()
        .map_err(|e| erreur(e, token))?;
    let mut octets = Vec::new();
    rep.into_reader()
        .take(TAILLE_MAX + 1)
        .read_to_end(&mut octets)
        .map_err(|e| format!("Téléchargement interrompu : {e}"))?;
    if octets.len() as u64 > TAILLE_MAX {
        return Err("Installateur trop gros (plus de 300 Mo), téléchargement annulé.".into());
    }
    if !octets.starts_with(b"MZ") {
        return Err("Le fichier téléchargé n'est pas un exécutable Windows.".into());
    }
    let chemin = std::env::temp_dir().join(ASSET);
    std::fs::write(&chemin, &octets).map_err(|e| format!("Écriture de {} : {e}", chemin.display()))?;
    std::process::Command::new(&chemin)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .spawn()
        .map_err(|e| format!("Lancement de l'installateur : {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compare_versions() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("v1.10.0", "1.9.9"));
        assert!(newer("1.0.1", "1"));
        assert!(newer("2", "1.99.99"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("v1.0", "1.0.0"));
        assert!(!newer("1.0.0-beta", "1.0.0"));
        assert!(!newer("0.9.0", "0.10.0"));
        assert!(!newer("abc", "0.0.0"));
    }

    #[test]
    fn parse_release_ok() {
        let v = json!({
            "tag_name": "v1.2.3",
            "body": "Nouveautés",
            "assets": [
                { "name": "autre.zip", "url": "https://api.github.com/repos/x/y/releases/assets/1" },
                { "name": "Brickmind-Setup.exe", "url": "https://api.github.com/repos/x/y/releases/assets/42" }
            ]
        });
        let r = parse_release(&v).unwrap();
        assert_eq!(r.version, "1.2.3");
        assert_eq!(r.notes, "Nouveautés");
        assert!(r.asset_url.ends_with("/assets/42"));
    }

    #[test]
    fn parse_release_incomplet() {
        // Asset absent
        let v = json!({ "tag_name": "v1.2.3", "assets": [{ "name": "autre.zip", "url": "u" }] });
        assert!(parse_release(&v).is_none());
        // Tag bizarre
        let v = json!({ "tag_name": "nightly", "assets": [{ "name": "Brickmind-Setup.exe", "url": "u" }] });
        assert!(parse_release(&v).is_none());
        // JSON vide
        assert!(parse_release(&json!({})).is_none());
        // Notes absentes : acceptées
        let v = json!({ "tag_name": "2.0", "assets": [{ "name": "Brickmind-Setup.exe", "url": "u" }] });
        assert_eq!(parse_release(&v).unwrap().notes, "");
    }
}
