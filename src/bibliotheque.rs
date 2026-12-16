//! Bibliothèque perso : les meilleurs morceaux d'un jeu (scripts, interface, modèles 3D),
//! gardés pour les remettre dans le jeu suivant.
//!
//! Rien de maison pour le format : Studio range la sélection en .rbxm (SerializationService,
//! le format natif de Roblox) et la passe en base64 (EncodingService) pour traverser le pont.
//! Les fichiers vont dans %APPDATA%\RobloxIA\bibliotheque ; on peut aussi les glisser à la main dans Studio.

use crate::bridge::Bridge;
use crate::mcp::Mcp;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Un morceau gardé (la fiche ; le contenu est dans le fichier .rbxm).
#[derive(Serialize, Deserialize, Clone)]
pub struct Piece {
    pub name: String,
    /// "Script", "Interface" ou "Modèle".
    pub kind: String,
    /// Service d'origine (Workspace, StarterGui…) : on le remet au même endroit.
    pub service: String,
    /// Jeu d'où il vient.
    pub from: String,
    pub date: String,
    /// Nom du fichier .rbxm dans le dossier de la bibliothèque.
    pub file: String,
}

/// Le pont du plugin refuse plus de 1 Mo : en base64, ça laisse ~700 Ko de .rbxm.
const MAX_BYTES: usize = 700_000;

pub fn dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("RobloxIA").join("bibliotheque"))
}

/// Range la sélection de Studio en .rbxm et renvoie « RBXM|genre|service|base64|FIN ».
const SAVE_LUAU: &str = r#"local sel = game:GetService("Selection"):Get()
if #sel == 0 then error("rien n'est sélectionné dans Studio") end
local kind = "modele"
if sel[1]:IsA("GuiBase2d") then kind = "ui" elseif sel[1]:IsA("LuaSourceContainer") then kind = "script" end
local top = sel[1]
while top.Parent and top.Parent ~= game do top = top.Parent end
local data = game:GetService("SerializationService"):SerializeInstancesAsync(sel)
local b64 = buffer.tostring(game:GetService("EncodingService"):Base64Encode(data))
return "RBXM|" .. kind .. "|" .. top.ClassName .. "|" .. b64 .. "|FIN""#;

/// Remet le contenu d'un .rbxm dans son service d'origine (Workspace si inconnu) et le sélectionne.
fn insert_luau(b64: &str, service: &str) -> String {
    format!(
        r#"local data = game:GetService("EncodingService"):Base64Decode(buffer.fromstring("{b64}"))
local items = game:GetService("SerializationService"):DeserializeInstancesAsync(data)
local ok, parent = pcall(game.GetService, game, "{service}")
if not ok or not parent then parent = workspace end
for _, i in items do i.Parent = parent end
game:GetService("Selection"):Set(items)
return #items .. " objet(s) ajouté(s) dans " .. parent.Name"#
    )
}

/// Lit la réponse de SAVE_LUAU, même entourée d'autre texte (le MCP peut en ajouter).
fn parse(out: &str) -> Result<(String, String, Vec<u8>), String> {
    let start = out.find("RBXM|").ok_or_else(|| format!("réponse inattendue de Studio : {}", out.chars().take(200).collect::<String>()))?;
    let mut f = out[start + 5..].splitn(4, '|');
    let (kind, service, b64) = (f.next().unwrap_or(""), f.next().unwrap_or(""), f.next().unwrap_or(""));
    if !f.next().is_some_and(|r| r.starts_with("FIN")) {
        return Err("réponse de Studio coupée".into());
    }
    let kind = match kind {
        "ui" => "Interface",
        "script" => "Script",
        _ => "Modèle",
    };
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| format!("base64 illisible : {e}"))?;
    // Un .rbxm binaire commence toujours par ces octets.
    if !bytes.starts_with(b"<roblox") {
        return Err("Studio n'a pas renvoyé un fichier .rbxm".into());
    }
    Ok((kind.into(), service.into(), bytes))
}

/// Nom de fichier sûr et unique : lettres et chiffres du nom + horodatage.
fn file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(40).collect();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    format!("{clean}_{t}.rbxm")
}

/// Garde la sélection actuelle de Studio dans la bibliothèque.
pub fn save_selection(bridge: &Bridge, mcp: &Option<Mcp>, name: &str, from: &str) -> Result<Piece, String> {
    let (kind, service, bytes) = parse(&crate::ai::run_in_studio(bridge, mcp, SAVE_LUAU)?)?;
    if bytes.len() > MAX_BYTES {
        return Err(format!("sélection trop grosse ({} Ko, 700 max) : garde-la plutôt en morceaux", bytes.len() / 1000));
    }
    let name = if name.trim().is_empty() { format!("{kind} du {}", crate::projects::now()) } else { name.trim().to_string() };
    let file = file_name(&name);
    let d = dir().ok_or("dossier APPDATA introuvable")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    std::fs::write(d.join(&file), &bytes).map_err(|e| format!("écriture du fichier : {e}"))?;
    Ok(Piece { name, kind, service, from: from.into(), date: crate::projects::now(), file })
}

/// Remet un morceau dans la place ouverte.
pub fn insert(bridge: &Bridge, mcp: &Option<Mcp>, piece: &Piece) -> Result<String, String> {
    let path = dir().ok_or("dossier APPDATA introuvable")?.join(&piece.file);
    let bytes = std::fs::read(&path).map_err(|e| format!("{} : {e}", path.display()))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    // Le service vient de notre propre fichier, mais on n'injecte que des lettres dans le Luau.
    let service: String = piece.service.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    crate::ai::run_in_studio(bridge, mcp, &insert_luau(&b64, &service))
}

/// Supprime le fichier d'un morceau (la fiche est retirée par l'appelant).
pub fn delete(piece: &Piece) {
    if let Some(d) = dir() {
        let _ = std::fs::remove_file(d.join(&piece.file));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_studio_reply() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"<roblox!\x89\xff");
        let (kind, svc, bytes) = parse(&format!("Résultat : \"RBXM|ui|StarterGui|{b64}|FIN\"")).unwrap();
        assert_eq!((kind.as_str(), svc.as_str()), ("Interface", "StarterGui"));
        assert!(bytes.starts_with(b"<roblox"));
        assert!(parse(&format!("RBXM|script|Workspace|{b64}")).is_err(), "coupée");
        assert!(parse("erreur").is_err());
        let not_rbxm = base64::engine::general_purpose::STANDARD.encode(b"bonjour");
        assert!(parse(&format!("RBXM|modele|Workspace|{not_rbxm}|FIN")).is_err());
    }

    #[test]
    fn safe_names() {
        let f = file_name("Mon \"UI\" ../boutique");
        assert!(f.starts_with("Mon__UI_____boutique_") && f.ends_with(".rbxm"), "{f}");
        assert!(insert_luau("QUJD", "StarterGui").contains("buffer.fromstring(\"QUJD\")"));
    }
}
