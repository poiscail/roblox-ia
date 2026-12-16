//! Plan de jeu : une fiche (genre, boucle, écrans, objets, règles) écrite par le chef,
//! modifiable, validée avant toute construction. Plus deux modèles de départ testables :
//! obby et tycoon, avec leur squelette Luau à poser dans Studio.

use crate::ai::{chat, extract_code, AiConfig};
use crate::bridge::Bridge;
use crate::mcp::Mcp;
use serde_json::json;

const WRITER: &str = "Tu es le CHEF DE PROJET d'un jeu Roblox. Écris la FICHE DE JEU à partir de l'idée du créateur. \
    S'il y a déjà une fiche, garde-la et modifie seulement ce qu'il demande. \
    Réponds UNIQUEMENT avec la fiche, en français, moins de 25 lignes, exactement ces 5 rubriques :\n\
    Genre : …\nBoucle de jeu : … (ce que le joueur fait encore et encore)\nÉcrans : … (menus, HUD)\n\
    Objets : … (décor, pièges, objets à ramasser ou acheter)\nRègles : … (victoire, mort, monnaie, sauvegarde)";

/// Le chef écrit (ou modifie) la fiche de jeu. Appel bloquant : à lancer dans un thread.
pub fn write(cfg: &AiConfig, current: &str, idea: &str) -> Result<String, String> {
    let user = if current.trim().is_empty() {
        format!("Idée du créateur : {idea}")
    } else {
        format!("Fiche actuelle :\n{current}\n\nDemande du créateur : {idea}")
    };
    let text = chat(cfg, &[json!({"role": "system", "content": WRITER}), json!({"role": "user", "content": user})])?;
    // extract_code enlève d'éventuels ``` autour de la fiche.
    let sheet = extract_code(&text);
    if sheet.contains("Genre") && sheet.contains("Règles") {
        Ok(sheet)
    } else {
        Err("le chef n'a pas renvoyé une fiche complète, réessaie".into())
    }
}

pub struct Template {
    pub name: &'static str,
    pub plan: &'static str,
    /// Construit le décor dans Studio ; `__SCRIPT__` est remplacé par `script`.
    build: &'static str,
    /// Le script serveur du jeu, posé dans ServerScriptService.
    script: &'static str,
}

impl Template {
    /// Le Luau à exécuter dans Studio.
    pub fn luau(&self) -> String {
        // Chaîne longue de niveau 4 : le script n'en contient pas.
        self.build.replace("__SCRIPT__", &format!("[====[\n{}]====]", self.script))
    }
}

pub const TEMPLATES: [Template; 2] = [
    Template { name: "Obby", plan: OBBY_PLAN, build: OBBY_BUILD, script: OBBY_SCRIPT },
    Template { name: "Tycoon", plan: TYCOON_PLAN, build: TYCOON_BUILD, script: TYCOON_SCRIPT },
];

pub fn template(name: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.name == name)
}

/// Exécute du Luau dans Studio (MCP officiel, sinon plugin).
pub fn run_in_studio(code: &str, bridge: &Bridge, mcp: &Option<Mcp>) -> Result<String, String> {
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

const OBBY_PLAN: &str = "Genre : obby (parcours d'obstacles)
Boucle de jeu : sauter de plateforme en plateforme, atteindre le drapeau suivant, recommencer plus haut.
Écrans : niveau actuel dans le classement (leaderstats).
Objets : 10 niveaux, plateformes de saut, sols de lave mortels, drapeaux de sauvegarde (checkpoints).
Règles : toucher la lave = mort ; on réapparaît au dernier drapeau atteint ; les drapeaux se prennent dans l'ordre ; fini au niveau 10.";

const OBBY_BUILD: &str = r#"local ServerScriptService = game:GetService("ServerScriptService")
local old = workspace:FindFirstChild("Obby")
if old then
	old:Destroy()
end
local obby = Instance.new("Folder")
obby.Name = "Obby"
local checkpoints = Instance.new("Folder")
checkpoints.Name = "Checkpoints"
checkpoints.Parent = obby
local lava = Instance.new("Folder")
lava.Name = "Lave"
lava.Parent = obby

local function block(name, size, pos, color, parent)
	local p = Instance.new("Part")
	p.Name = name
	p.Size = size
	p.Position = pos
	p.Color = color
	p.Anchored = true
	p.Parent = parent
	return p
end

local spawn = Instance.new("SpawnLocation")
spawn.Size = Vector3.new(12, 1, 12)
spawn.Position = Vector3.new(0, 0.5, 0)
spawn.Anchored = true
spawn.Parent = obby

local LEVELS = 10
for i = 1, LEVELS do
	local x = i * 30
	local y = 0.5 + i
	local hue = (i - 1) / LEVELS
	block("Saut" .. i .. "a", Vector3.new(6, 1, 6), Vector3.new(x - 20, y, 0), Color3.fromHSV(hue, 0.6, 1), obby)
	block("Saut" .. i .. "b", Vector3.new(5, 1, 5), Vector3.new(x - 12, y, 0), Color3.fromHSV(hue, 0.6, 1), obby)
	local floor = block(tostring(i), Vector3.new(30, 1, 24), Vector3.new(x - 15, -6, 0), Color3.fromRGB(255, 80, 30), lava)
	floor.Material = Enum.Material.Neon
	block(tostring(i), Vector3.new(8, 1, 8), Vector3.new(x, y, 0), Color3.fromRGB(80, 220, 120), checkpoints)
end
obby.Parent = workspace

local oldScript = ServerScriptService:FindFirstChild("ObbyJeu")
if oldScript then
	oldScript:Destroy()
end
local s = Instance.new("Script")
s.Name = "ObbyJeu"
s.Source = __SCRIPT__
s.Parent = ServerScriptService
return "Obby de " .. LEVELS .. " niveaux posé : Workspace.Obby et ServerScriptService.ObbyJeu""#;

const OBBY_SCRIPT: &str = r#"local Players = game:GetService("Players")
local obby = workspace:WaitForChild("Obby")
local checkpoints = obby:WaitForChild("Checkpoints")

for _, part in obby:WaitForChild("Lave"):GetChildren() do
	part.Touched:Connect(function(hit)
		local humanoid = hit.Parent and hit.Parent:FindFirstChildOfClass("Humanoid")
		if humanoid then
			humanoid.Health = 0
		end
	end)
end

for _, cp in checkpoints:GetChildren() do
	local n = tonumber(cp.Name)
	cp.Touched:Connect(function(hit)
		local player = Players:GetPlayerFromCharacter(hit.Parent)
		local stats = player and player:FindFirstChild("leaderstats")
		local level = stats and stats:FindFirstChild("Niveau")
		if level and n and level.Value == n - 1 then
			level.Value = n
		end
	end)
end

Players.PlayerAdded:Connect(function(player)
	local stats = Instance.new("Folder")
	stats.Name = "leaderstats"
	stats.Parent = player
	local level = Instance.new("IntValue")
	level.Name = "Niveau"
	level.Parent = stats
	player.CharacterAdded:Connect(function(character)
		local cp = checkpoints:FindFirstChild(tostring(level.Value))
		if cp then
			local root = character:WaitForChild("HumanoidRootPart")
			task.wait()
			root.CFrame = cp.CFrame + Vector3.new(0, 4, 0)
		end
	end)
end)
"#;

const TYCOON_PLAN: &str = "Genre : tycoon
Boucle de jeu : réclamer sa base, les machines font tomber des blocs, le collecteur les change en argent, acheter de nouvelles machines pour gagner plus vite.
Écrans : argent dans le classement (leaderstats).
Objets : une base, une porte pour la réclamer, des droppers, un collecteur, un bouton d'achat (2e dropper à 50).
Règles : un seul propriétaire ; chaque bloc vaut 5 ; un achat retire son prix ; la base se libère quand le propriétaire part.";

const TYCOON_BUILD: &str = r#"local ServerScriptService = game:GetService("ServerScriptService")
local old = workspace:FindFirstChild("Tycoon")
if old then
	old:Destroy()
end
local tycoon = Instance.new("Model")
tycoon.Name = "Tycoon"
local droppers = Instance.new("Folder")
droppers.Name = "Droppers"
droppers.Parent = tycoon

local function block(name, size, pos, color, parent)
	local p = Instance.new("Part")
	p.Name = name
	p.Size = size
	p.Position = pos
	p.Color = color
	p.Anchored = true
	p.Parent = parent
	return p
end

block("Base", Vector3.new(40, 1, 40), Vector3.new(0, 0.5, 0), Color3.fromRGB(120, 120, 130), tycoon)
local door = block("Porte", Vector3.new(8, 1, 4), Vector3.new(0, 1.1, 22), Color3.fromRGB(240, 200, 60), tycoon)
door.Material = Enum.Material.Neon
block("Collecteur", Vector3.new(16, 1, 6), Vector3.new(0, 1.5, -10), Color3.fromRGB(60, 200, 120), tycoon)
for i = 1, 2 do
	local d = block("Dropper" .. i, Vector3.new(3, 3, 3), Vector3.new(i * 8 - 12, 12, -10), Color3.fromRGB(70, 90, 200), droppers)
	d:SetAttribute("Actif", i == 1)
	d.Transparency = i == 1 and 0 or 0.8
end
local button = block("Bouton", Vector3.new(4, 1, 4), Vector3.new(12, 1.1, 8), Color3.fromRGB(230, 70, 70), tycoon)
button:SetAttribute("Prix", 50)
tycoon.Parent = workspace

local oldScript = ServerScriptService:FindFirstChild("TycoonJeu")
if oldScript then
	oldScript:Destroy()
end
local s = Instance.new("Script")
s.Name = "TycoonJeu"
s.Source = __SCRIPT__
s.Parent = ServerScriptService
return "Tycoon posé : Workspace.Tycoon et ServerScriptService.TycoonJeu""#;

const TYCOON_SCRIPT: &str = r#"local Players = game:GetService("Players")
local Debris = game:GetService("Debris")
local tycoon = workspace:WaitForChild("Tycoon")
local door = tycoon:WaitForChild("Porte")
local droppers = tycoon:WaitForChild("Droppers")
local owner = nil

local function money(player)
	local stats = player:FindFirstChild("leaderstats")
	return stats and stats:FindFirstChild("Argent")
end

Players.PlayerAdded:Connect(function(player)
	local stats = Instance.new("Folder")
	stats.Name = "leaderstats"
	stats.Parent = player
	local cash = Instance.new("IntValue")
	cash.Name = "Argent"
	cash.Parent = stats
end)

Players.PlayerRemoving:Connect(function(player)
	if player == owner then
		owner = nil
		door.Color = Color3.fromRGB(240, 200, 60)
	end
end)

door.Touched:Connect(function(hit)
	local player = Players:GetPlayerFromCharacter(hit.Parent)
	if player and not owner then
		owner = player
		door.Color = Color3.fromRGB(60, 220, 90)
	end
end)

tycoon:WaitForChild("Collecteur").Touched:Connect(function(hit)
	local value = hit:GetAttribute("Valeur")
	if value then
		hit:Destroy()
		local cash = owner and money(owner)
		if cash then
			cash.Value += value
		end
	end
end)

local function drop(dropper)
	while true do
		task.wait(2)
		if owner and dropper:GetAttribute("Actif") then
			local p = Instance.new("Part")
			p.Size = Vector3.new(1, 1, 1)
			p.Position = dropper.Position - Vector3.new(0, 3, 0)
			p:SetAttribute("Valeur", 5)
			p.Parent = tycoon
			Debris:AddItem(p, 20)
		end
	end
end
for _, d in droppers:GetChildren() do
	task.spawn(drop, d)
end

local button = tycoon:WaitForChild("Bouton")
local price = button:GetAttribute("Prix")
button.Touched:Connect(function(hit)
	local player = Players:GetPlayerFromCharacter(hit.Parent)
	local cash = player and player == owner and money(player)
	if cash and cash.Value >= price then
		cash.Value -= price
		local second = droppers:WaitForChild("Dropper2")
		second:SetAttribute("Actif", true)
		second.Transparency = 0
		button:Destroy()
	end
end)
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{check_syntax, lint};

    #[test]
    fn templates_are_valid_luau() {
        for t in &TEMPLATES {
            for (what, code) in [("décor", t.luau()), ("script", t.script.to_string())] {
                assert_eq!(check_syntax(&code), Ok(()), "{} {what}", t.name);
                assert!(lint(&code).is_empty(), "{} {what} : {:?}", t.name, lint(&code));
            }
            assert!(!t.script.contains("]====]"));
            assert!(t.plan.starts_with("Genre") && t.plan.contains("Règles"));
        }
        assert!(template("Obby").is_some() && template("Rien").is_none());
    }

    #[test]
    fn writer_with_fake_ai() {
        let server = tiny_http::Server::http("127.0.0.1:34997").unwrap();
        std::thread::spawn(move || {
            for (k, req) in server.incoming_requests().enumerate() {
                let answer = if k == 0 { "```\nGenre : obby\nBoucle de jeu : sauter\nÉcrans : HUD\nObjets : lave\nRègles : lave = mort\n```" } else { "Désolé" };
                let resp = json!({"choices": [{"message": {"content": answer}}]}).to_string();
                let _ = req.respond(tiny_http::Response::from_string(resp));
            }
        });
        let cfg = AiConfig { url: "http://127.0.0.1:34997/v1/chat/completions".into(), model: "faux".into(), ..AiConfig::default() };
        let sheet = write(&cfg, "", "un obby de lave").unwrap();
        assert!(sheet.starts_with("Genre : obby") && sheet.ends_with("lave = mort"), "{sheet}");
        assert!(write(&cfg, &sheet, "plus dur").is_err());
    }
}
