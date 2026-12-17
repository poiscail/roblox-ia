//! Export du jeu vers un projet Rojo (des fichiers, à garder sur GitHub).
//!
//! Rien de maison pour la conversion : Studio range la place en un seul .rbxm (comme la
//! bibliothèque), puis l'outil officiel `rojo syncback` (Rojo 7.7+, MPL-2.0, appelé comme
//! programme) écrit les scripts en .luau et le reste en .rbxm. On ajoute juste
//! default.project.json pour pouvoir refaire la place avec `rojo build` ou `rojo serve`.

use crate::bibliotheque;
use crate::mcp::Mcp;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// (dossier dans src/, chemin du service dans la place). Les services sans contenu à nous sont ignorés.
const SERVICES: &[(&str, &str)] = &[
    ("Workspace", "Workspace"),
    ("Lighting", "Lighting"),
    ("ReplicatedFirst", "ReplicatedFirst"),
    ("ReplicatedStorage", "ReplicatedStorage"),
    ("ServerScriptService", "ServerScriptService"),
    ("ServerStorage", "ServerStorage"),
    ("StarterGui", "StarterGui"),
    ("StarterPack", "StarterPack"),
    ("StarterPlayerScripts", "StarterPlayer.StarterPlayerScripts"),
    ("StarterCharacterScripts", "StarterPlayer.StarterCharacterScripts"),
    ("SoundService", "SoundService"),
    ("Teams", "Teams"),
    ("LocalizationService", "LocalizationService"),
];

/// Copie le contenu de chaque service dans un dossier « Jeu » et le range en .rbxm.
/// Laissés de côté : terrain et caméra (Rojo ne sait pas les relire), sauvegardes de l'appli.
fn export_luau() -> String {
    let list: Vec<String> = SERVICES.iter().map(|(k, p)| format!("{{\"{k}\", \"{p}\"}}")).collect();
    format!(
        r#"local root = Instance.new("Folder")
root.Name = "Jeu"
for _, s in {{{}}} do
	local src = game
	for part in string.gmatch(s[2], "[^.]+") do src = src and src:FindFirstChild(part) end
	if src then
		local f = Instance.new("Folder")
		f.Name = s[1]
		for _, c in src:GetChildren() do
			if not c:IsA("Terrain") and not c:IsA("Camera") and c.Name ~= "RobloxIA_Sauvegardes" then
				local ok, copy = pcall(c.Clone, c)
				if ok and copy then copy.Parent = f end
			end
		end
		if #f:GetChildren() > 0 then f.Parent = root else f:Destroy() end
	end
end
local data = game:GetService("SerializationService"):SerializeInstancesAsync({{root}})
root:Destroy()
local b64 = buffer.tostring(game:GetService("EncodingService"):Base64Encode(data))
return "RBXM|jeu|Jeu|" .. b64 .. "|FIN""#,
        list.join(", ")
    )
}

/// Cherche rojo : Rokit l'installe dans ~/.rokit/bin, sinon le PATH.
pub fn find() -> Option<PathBuf> {
    let rokit = std::env::var_os("USERPROFILE").map(|d| PathBuf::from(d).join(".rokit").join("bin").join("rojo.exe"));
    rokit.into_iter().chain([PathBuf::from("rojo")]).find(|p| {
        Command::new(p).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    })
}

pub fn dir(game: &str) -> Option<PathBuf> {
    let clean: String = game.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(40).collect();
    let clean = if clean.trim_matches('_').is_empty() { "jeu".to_string() } else { clean };
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("RobloxIA").join("rojo").join(clean))
}

/// default.project.json : chaque dossier de src/ remis dans son service.
fn project_json(name: &str, root: &Path) -> Value {
    let mut tree = Map::new();
    tree.insert("$className".into(), json!("DataModel"));
    let mut player = Map::new();
    for (key, path) in SERVICES {
        if !root.join("src").join(key).is_dir() {
            continue;
        }
        let node = json!({ "$className": key, "$path": format!("src/{key}") });
        match path.split_once('.') {
            Some(_) => {
                player.insert((*key).into(), node);
            }
            None => {
                tree.insert((*key).into(), node);
            }
        }
    }
    if !player.is_empty() {
        player.insert("$className".into(), json!("StarterPlayer"));
        tree.insert("StarterPlayer".into(), Value::Object(player));
    }
    json!({ "name": name, "tree": tree })
}

/// Exporte la place ouverte dans Studio vers %APPDATA%\RobloxIA\rojo\<jeu>. Refaire l'export met les fichiers à jour.
pub fn export(mcp: &Mcp, game: &str) -> Result<String, String> {
    let rojo = find().ok_or("Rojo introuvable : installe-le (rokit add rojo-rbx/rojo, ou https://github.com/rojo-rbx/rojo/releases)")?;
    let (_, _, bytes) = bibliotheque::parse(&mcp.run_luau(&export_luau())?)?;
    let root = dir(game).ok_or("dossier APPDATA introuvable")?;
    std::fs::create_dir_all(root.join("src")).map_err(|e| e.to_string())?;
    let input = std::env::temp_dir().join("robloxia-export.rbxm");
    std::fs::write(&input, &bytes).map_err(|e| format!("écriture du .rbxm : {e}"))?;
    let name = if game.trim().is_empty() { "Jeu" } else { game.trim() };
    let write = |file: &str, v: Value| std::fs::write(root.join(file), serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| e.to_string());
    write("syncback.project.json", json!({ "name": name, "tree": { "$path": "src" } }))?;
    let out = Command::new(&rojo)
        .current_dir(&root)
        .args(["syncback", "syncback.project.json", "--non-interactive", "--input"])
        .arg(&input)
        .output()
        .map_err(|e| format!("lancement de rojo : {e}"))?;
    let _ = std::fs::remove_file(&input);
    if !out.status.success() {
        return Err(format!("rojo syncback a échoué :\n{}", String::from_utf8_lossy(&out.stderr)));
    }
    write("default.project.json", project_json(name, &root))?;
    Ok(format!("jeu exporté vers Rojo dans {}", root.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luau_lists_services() {
        let l = export_luau();
        assert!(l.contains(r#"{"StarterPlayerScripts", "StarterPlayer.StarterPlayerScripts"}"#), "{l}");
        assert!(l.contains("RBXM|jeu|Jeu|"));
    }

    #[test]
    fn project_maps_existing_folders() {
        let root = std::env::temp_dir().join(format!("robloxia-rojo-{}", std::process::id()));
        for d in ["Workspace", "StarterPlayerScripts"] {
            std::fs::create_dir_all(root.join("src").join(d)).unwrap();
        }
        let p = project_json("Obby", &root);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(p["tree"]["Workspace"]["$path"], "src/Workspace");
        assert_eq!(p["tree"]["StarterPlayer"]["StarterPlayerScripts"]["$className"], "StarterPlayerScripts");
        assert!(p["tree"].get("Lighting").is_none());
    }
}
