//! Sécurité et annulation (lot 5) : avant que chaque agent touche à la place, une copie de
//! sauvegarde est rangée dans ServerStorage/RobloxIA_Sauvegardes (les scripts n'y tournent pas).
//! « Annuler » remet la place comme elle était juste avant ce travail : ça défait aussi les
//! travaux faits après. Marche avec le MCP officiel comme avec le plugin (c'est du Luau).
//! Les 5 dernières sauvegardes sont gardées, et elles restent dans la place enregistrée.

use crate::bridge::Bridge;
use crate::mcp::Mcp;
use serde_json::json;

/// Nombre de sauvegardes gardées dans la place.
pub const MAX: usize = 5;

/// Début commun des deux scripts : où sont les sauvegardes et ce qui est copié.
const COMMON: &str = r#"local ID = "__ID__"
local ServerStorage = game:GetService("ServerStorage")
local root = ServerStorage:FindFirstChild("RobloxIA_Sauvegardes")
-- Ce qui est copié : les enfants de ces conteneurs (le terrain et l'éclairage à part).
local PATHS = {
	{ "Workspace" }, { "Lighting" }, { "ReplicatedStorage" }, { "ServerScriptService" },
	{ "ServerStorage" }, { "StarterGui" }, { "StarterPack" }, { "SoundService" },
	{ "StarterPlayer", "StarterPlayerScripts" }, { "StarterPlayer", "StarterCharacterScripts" },
}
local LIGHT = {
	"Ambient", "Brightness", "ClockTime", "ColorShift_Bottom", "ColorShift_Top", "EnvironmentDiffuseScale",
	"EnvironmentSpecularScale", "ExposureCompensation", "FogColor", "FogEnd", "FogStart",
	"GeographicLatitude", "GlobalShadows", "OutdoorAmbient",
}
local function container(path)
	local inst = game:GetService(path[1])
	for i = 2, #path do
		inst = inst and inst:FindFirstChild(path[i])
	end
	return inst
end
-- Jamais copié ni effacé : la caméra, le terrain, nos sauvegardes, ce que Studio interdit de copier.
local function skip(c)
	return not c.Archivable or c == root or c:IsA("Terrain") or c:IsA("Camera")
end
"#;

const SNAPSHOT: &str = r#"if not root then
	root = Instance.new("Folder")
	root.Name = "RobloxIA_Sauvegardes"
	root.Parent = ServerStorage
end
local snap = Instance.new("Folder")
snap.Name = ID
local count = 0
for i, path in PATHS do
	local box = Instance.new("Folder")
	box.Name = tostring(i)
	box.Parent = snap
	local from = container(path)
	if from then
		for _, c in from:GetChildren() do
			if not skip(c) then
				local ok, copy = pcall(c.Clone, c)
				if ok and copy then
					copy.Parent = box
					count += 1
				end
			end
		end
	end
end
local lighting = game:GetService("Lighting")
for _, p in LIGHT do
	pcall(function()
		snap:SetAttribute(p, lighting[p])
	end)
end
pcall(function()
	local terrain = workspace.Terrain:CopyRegion(workspace.Terrain.MaxExtents)
	terrain.Name = "Terrain"
	terrain.Parent = snap
end)
snap.Parent = root
local all = root:GetChildren()
table.sort(all, function(a, b)
	return a.Name < b.Name
end)
for i = 1, #all - __MAX__ do
	all[i]:Destroy()
end
return "sauvegarde " .. ID .. " : " .. count .. " objets copiés"
"#;

const RESTORE: &str = r#"local snap = root and root:FindFirstChild(ID)
if not snap then
	error("sauvegarde " .. ID .. " introuvable dans ServerStorage (supprimée ou place différente)")
end
for i, path in PATHS do
	local to = container(path)
	local box = snap:FindFirstChild(tostring(i))
	if to and box then
		for _, c in to:GetChildren() do
			if not skip(c) then
				pcall(c.Destroy, c)
			end
		end
		for _, c in box:GetChildren() do
			c:Clone().Parent = to
		end
	end
end
local lighting = game:GetService("Lighting")
for name, value in snap:GetAttributes() do
	pcall(function()
		lighting[name] = value
	end)
end
local terrain = snap:FindFirstChild("Terrain")
if terrain then
	pcall(function()
		workspace.Terrain:Clear()
		workspace.Terrain:PasteRegion(terrain, workspace.Terrain.MaxExtents.Min, true)
	end)
end
return "place remise comme avant (sauvegarde " .. ID .. ")"
"#;

/// Identifiant d'une sauvegarde : l'heure en millisecondes (13 chiffres, donc triable comme texte).
pub fn new_id() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{ms:013}")
}

fn with_id(body: &str, id: &str) -> String {
    // L'ID n'a que des chiffres : rien ne peut sortir de la chaîne Luau.
    let id: String = id.chars().filter(char::is_ascii_digit).collect();
    format!("{COMMON}{body}").replace("__ID__", &id).replace("__MAX__", &MAX.to_string())
}

pub fn snapshot_code(id: &str) -> String {
    with_id(SNAPSHOT, id)
}

pub fn restore_code(id: &str) -> String {
    with_id(RESTORE, id)
}

/// Lance du Luau dans Studio : MCP officiel, sinon plugin s'il est connecté.
fn run(bridge: &Bridge, mcp: &Option<Mcp>, code: &str) -> Result<String, String> {
    match mcp {
        Some(m) => m.run_luau(code),
        None if bridge.studio_connected().is_none() => Err("Studio n'est pas connecté".into()),
        None => match bridge.send_and_wait("run_code", json!({ "code": code }), 60) {
            Some(r) if r.ok => Ok(r.message),
            Some(r) => Err(r.message),
            None => Err("Studio n'a pas répondu".into()),
        },
    }
}

/// Copie la place avant un travail. Renvoie l'ID de la sauvegarde.
pub fn snapshot(bridge: &Bridge, mcp: &Option<Mcp>) -> Result<String, String> {
    let id = new_id();
    run(bridge, mcp, &snapshot_code(&id)).map(|_| id)
}

/// Remet la place comme dans la sauvegarde `id`.
pub fn restore(bridge: &Bridge, mcp: &Option<Mcp>, id: &str) -> Result<String, String> {
    run(bridge, mcp, &restore_code(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{check_syntax, lint};

    #[test]
    fn scripts_are_valid() {
        for code in [snapshot_code("1797456600000"), restore_code("1797456600000")] {
            assert_eq!(check_syntax(&code), Ok(()), "{code}");
            assert!(lint(&code).is_empty(), "{:?}", lint(&code));
            assert!(code.contains("\"1797456600000\"") && !code.contains("__"));
        }
        assert!(restore_code("12\"..evil()..\"3").contains("local ID = \"123\""));
        let (a, b) = (new_id(), new_id());
        assert_eq!(a.len(), 13);
        assert!(a <= b);
    }

    #[test]
    fn works_with_fake_studio() {
        let mcp = Some(crate::mcp::tests::fake());
        let id = snapshot(&Bridge::default(), &mcp).unwrap();
        assert!(restore(&Bridge::default(), &mcp, &id).is_ok());
        assert!(snapshot(&Bridge::default(), &None).unwrap_err().contains("pas connecté"));
    }
}
