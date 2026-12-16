//! Agent Modèles 3D : l'IA écrit du Sculta-Pipe, l'outil externe Sculta (GPL-3, appelé comme programme,
//! pas copié) le transforme en .glb/.obj + aperçu .png, à importer dans Studio (Fichier > Importer 3D).

use crate::ai::{self, AiConfig};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const INSTALL_PS1: &str = "irm https://raw.githubusercontent.com/wrong-nebula/sculta/main/scripts/install.ps1 | iex";

const PROMPT: &str = "Tu es l'agent Modèles 3D d'un studio Roblox. Tu modélises UN objet avec le langage Sculta-Pipe \
décrit ci-dessous. 1 unité = 1 stud Roblox (un personnage fait environ 5 studs de haut). Garde un nombre de faces \
raisonnable (moins de 10 000), donne des couleurs avec color(). Préfixe les pièces intermédiaires par _ : seule la \
dernière pièce est exportée, elle doit contenir tout l'objet. Réponds UNIQUEMENT avec le code, sans explication.\n\n";

pub struct Model {
    pub name: String,
    pub code: String,
    pub glb: PathBuf,
    pub obj: PathBuf,
    pub png: PathBuf,
}

/// Cherche sculta : d'abord là où l'installeur Windows le met, sinon dans le PATH.
pub fn find() -> Option<PathBuf> {
    let installed = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("sculta").join("bin").join("sculta.exe"));
    let candidates = installed.into_iter().chain([PathBuf::from("sculta")]);
    candidates.into_iter().find(|p| Command::new(p).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()))
}

/// Lance l'installeur officiel de Sculta (Windows, sans Rust ni Node).
pub fn install() -> Result<String, String> {
    let out = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", INSTALL_PS1])
        .output()
        .map_err(|e| format!("PowerShell introuvable : {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() && find().is_some() {
        Ok("Sculta installé.".into())
    } else {
        Err(format!("Installation de Sculta échouée :\n{text}"))
    }
}

fn out_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("RobloxIA").join("modeles")
}

/// Nom de fichier simple tiré de la demande : "Une épée !" -> "une--p-e".
fn slug(text: &str) -> String {
    let s: String = text.chars().take(30).map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "modele".into() } else { s }
}

/// Retire les ``` que les modèles ajoutent souvent autour du code.
fn strip_fences(text: &str) -> String {
    let t = text.trim();
    let Some(start) = t.find("```") else { return t.to_string() };
    let body = &t[start + 3..];
    let body = body.split_once('\n').map(|(_, rest)| rest).unwrap_or(body);
    body.split("```").next().unwrap_or(body).trim().to_string()
}

/// Exécute le script avec sculta ; renvoie l'erreur de Sculta telle quelle pour que l'IA la corrige.
fn eval(sculta: &Path, code: &str, base: &Path) -> Result<(), String> {
    let script = base.with_extension("sculta");
    std::fs::write(&script, code).map_err(|e| e.to_string())?;
    let out = Command::new(sculta)
        .arg("eval")
        .arg("--strict")
        .args(["--out".as_ref(), base.with_extension("glb").as_os_str()])
        .args(["--out".as_ref(), base.with_extension("obj").as_os_str()])
        .args(["--render".as_ref(), base.with_extension("png").as_os_str()])
        .arg(&script)
        .output()
        .map_err(|e| format!("Impossible de lancer sculta : {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr))
    }
}

fn ask(cfg: &AiConfig, system: &str, user: &str) -> Result<String, String> {
    let r = ai::chat(cfg, &[json!({"role": "system", "content": system}), json!({"role": "user", "content": user})])?;
    Ok(strip_fences(&r))
}

/// Demande le modèle à l'IA, le fabrique avec Sculta, et laisse l'IA corriger une fois en cas d'erreur.
pub fn generate(cfg: &AiConfig, request: &str) -> Result<Model, String> {
    let sculta = find().ok_or("Sculta n'est pas installé : clique « Installer Sculta ».")?;
    let spec = Command::new(&sculta).arg("spec").output().map_err(|e| e.to_string())?;
    let system = PROMPT.to_string() + &String::from_utf8_lossy(&spec.stdout);
    let dir = out_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Impossible de créer {} : {e}", dir.display()))?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let name = format!("{}-{stamp}", slug(request));
    let base = dir.join(&name);

    let mut code = ask(cfg, &system, request)?;
    if let Err(err) = eval(&sculta, &code, &base) {
        let retry = format!("Demande : {request}\n\nTon code :\n{code}\n\nSculta a répondu :\n{err}\n\nCorrige le code.");
        code = ask(cfg, &system, &retry)?;
        eval(&sculta, &code, &base).map_err(|e| format!("Sculta refuse le modèle même après correction :\n{e}"))?;
    }
    Ok(Model { name, code, glb: base.with_extension("glb"), obj: base.with_extension("obj"), png: base.with_extension("png") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nettoyage() {
        assert_eq!(strip_fences("```sculta\na = box(1,1,1)\n```\nVoilà"), "a = box(1,1,1)");
        assert_eq!(strip_fences(" a = box(1,1,1) "), "a = box(1,1,1)");
        assert_eq!(slug("Une épée en fer !"), "une--p-e-en-fer");
        assert_eq!(slug("!!!"), "modele");
    }

    /// Lancé seulement si sculta est installé sur la machine.
    #[test]
    fn sculta_exporte() {
        let Some(sculta) = find() else { return };
        let base = std::env::temp_dir().join("roblox-ia-test-modele");
        eval(&sculta, "_b = box(4,4,1)\nmaison = _b | add(cone(3,0,2) | on(_b))", &base).unwrap();
        assert!(base.with_extension("glb").exists() && base.with_extension("png").exists());
        assert!(eval(&sculta, "x = boite(", &base).is_err());
    }
}
