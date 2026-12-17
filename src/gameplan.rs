//! Plan de jeu : une fiche (genre, boucle, écrans, objets, règles) écrite par le chef,
//! modifiable, validée avant toute construction. Plus six modèles de départ testables :
//! obby, tycoon, simulator, horreur, course et combat, avec leur squelette Luau à poser dans Studio.

use crate::ai::{chat, extract_code, AiConfig};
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

pub const TEMPLATES: [Template; 6] = [
    Template { name: "Obby", plan: OBBY_PLAN, build: OBBY_BUILD, script: OBBY_SCRIPT },
    Template { name: "Tycoon", plan: TYCOON_PLAN, build: TYCOON_BUILD, script: TYCOON_SCRIPT },
    Template { name: "Simulator", plan: SIMULATOR_PLAN, build: SIMULATOR_BUILD, script: SIMULATOR_SCRIPT },
    Template { name: "Horreur", plan: HORROR_PLAN, build: HORROR_BUILD, script: HORROR_SCRIPT },
    Template { name: "Course", plan: RACE_PLAN, build: RACE_BUILD, script: RACE_SCRIPT },
    Template { name: "Combat", plan: COMBAT_PLAN, build: COMBAT_BUILD, script: COMBAT_SCRIPT },
];

pub fn template(name: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.name == name)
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

const SIMULATOR_PLAN: &str = "Genre : simulator (collecte et amélioration)
Boucle de jeu : toucher les orbes pour gagner des pièces, échanger les pièces contre de la puissance, collecter plus vite.
Écrans : Pièces et Puissance dans le classement (leaderstats).
Objets : un champ de 20 orbes lumineux, une zone d'amélioration verte.
Règles : un orbe rapporte autant de pièces que la Puissance ; il réapparaît 5 s après ; un point de Puissance coûte 10 × Puissance pièces.";

const SIMULATOR_BUILD: &str = r#"local ServerScriptService = game:GetService("ServerScriptService")
local old = workspace:FindFirstChild("Simulator")
if old then
	old:Destroy()
end
local sim = Instance.new("Folder")
sim.Name = "Simulator"
local orbs = Instance.new("Folder")
orbs.Name = "Orbes"
orbs.Parent = sim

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

block("Sol", Vector3.new(120, 1, 120), Vector3.new(0, 0.5, 0), Color3.fromRGB(90, 160, 90), sim)
local spawn = Instance.new("SpawnLocation")
spawn.Size = Vector3.new(8, 1, 8)
spawn.Position = Vector3.new(0, 1.5, -40)
spawn.Anchored = true
spawn.Parent = sim

for i = 1, 20 do
	local x = ((i - 1) % 5) * 12 - 24
	local z = math.floor((i - 1) / 5) * 12 - 10
	local orb = block("Orbe" .. i, Vector3.new(3, 3, 3), Vector3.new(x, 3, z), Color3.fromRGB(255, 210, 60), orbs)
	orb.Shape = Enum.PartType.Ball
	orb.Material = Enum.Material.Neon
	orb.CanCollide = false
end

local pad = block("Amelioration", Vector3.new(10, 1, 10), Vector3.new(40, 1.1, -40), Color3.fromRGB(60, 220, 120), sim)
pad.Material = Enum.Material.Neon
sim.Parent = workspace

local oldScript = ServerScriptService:FindFirstChild("SimulatorJeu")
if oldScript then
	oldScript:Destroy()
end
local s = Instance.new("Script")
s.Name = "SimulatorJeu"
s.Source = __SCRIPT__
s.Parent = ServerScriptService
return "Simulator posé : Workspace.Simulator et ServerScriptService.SimulatorJeu""#;

const SIMULATOR_SCRIPT: &str = r#"local Players = game:GetService("Players")
local sim = workspace:WaitForChild("Simulator")
local RESPAWN = 5

local function stat(player, name)
	local stats = player:FindFirstChild("leaderstats")
	return stats and stats:FindFirstChild(name)
end

Players.PlayerAdded:Connect(function(player)
	local stats = Instance.new("Folder")
	stats.Name = "leaderstats"
	stats.Parent = player
	local coins = Instance.new("IntValue")
	coins.Name = "Pièces"
	coins.Parent = stats
	local power = Instance.new("IntValue")
	power.Name = "Puissance"
	power.Value = 1
	power.Parent = stats
end)

for _, orb in sim:WaitForChild("Orbes"):GetChildren() do
	orb.Touched:Connect(function(hit)
		local player = Players:GetPlayerFromCharacter(hit.Parent)
		local coins = player and stat(player, "Pièces")
		local power = player and stat(player, "Puissance")
		if coins and power and orb.Transparency == 0 then
			coins.Value += power.Value
			orb.Transparency = 1
			task.delay(RESPAWN, function()
				orb.Transparency = 0
			end)
		end
	end)
end

local busy = {}
sim:WaitForChild("Amelioration").Touched:Connect(function(hit)
	local player = Players:GetPlayerFromCharacter(hit.Parent)
	local coins = player and stat(player, "Pièces")
	local power = player and stat(player, "Puissance")
	if not (coins and power) or busy[player] then
		return
	end
	busy[player] = true
	local price = 10 * power.Value
	if coins.Value >= price then
		coins.Value -= price
		power.Value += 1
	end
	task.wait(1)
	busy[player] = nil
end)
"#;

const HORROR_PLAN: &str = "Genre : horreur (évasion)
Boucle de jeu : explorer le manoir sombre, trouver les clés en évitant le monstre, ouvrir la porte de sortie.
Écrans : clés ramassées dans le classement (leaderstats).
Objets : couloirs et salles dans la nuit et le brouillard, 3 clés lumineuses, une porte de sortie rouge, un monstre qui poursuit le joueur le plus proche.
Règles : toucher le monstre = mort ; les clés comptent pour tout le serveur ; la porte s'ouvre quand les 3 clés sont trouvées ; la passer = victoire.";

const HORROR_BUILD: &str = r#"local ServerScriptService = game:GetService("ServerScriptService")
local Lighting = game:GetService("Lighting")
Lighting.ClockTime = 0
Lighting.Brightness = 0
Lighting.FogColor = Color3.fromRGB(5, 5, 10)
Lighting.FogStart = 0
Lighting.FogEnd = 60
local old = workspace:FindFirstChild("Manoir")
if old then
	old:Destroy()
end
local map = Instance.new("Model")
map.Name = "Manoir"
local keys = Instance.new("Folder")
keys.Name = "Cles"
keys.Parent = map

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

local GREY = Color3.fromRGB(50, 45, 45)
block("Sol", Vector3.new(100, 1, 100), Vector3.new(0, 0.5, 0), Color3.fromRGB(35, 30, 30), map)
local walls = {
	{ 100, 0, 0, 50 }, { 100, 0, 0, -50 }, { 1, 100, 50, 0 }, { 1, 100, -50, 0 },
	{ 60, 0, -20, 20 }, { 60, 0, 20, -20 }, { 1, 24, 10, 38 }, { 1, 24, -10, -38 }, { 1, 30, 0, 0 },
}
for i, w in walls do
	block("Mur" .. i, Vector3.new(math.max(w[1], 1), 12, math.max(w[2], 1)), Vector3.new(w[3], 7, w[4]), GREY, map)
end

local spawn = Instance.new("SpawnLocation")
spawn.Size = Vector3.new(6, 1, 6)
spawn.Position = Vector3.new(-40, 1.5, -40)
spawn.Anchored = true
spawn.Parent = map

for i, pos in { Vector3.new(40, 2, -40), Vector3.new(-40, 2, 40), Vector3.new(20, 2, 0) } do
	local key = block("Cle" .. i, Vector3.new(1, 1, 2), pos, Color3.fromRGB(255, 220, 60), keys)
	key.Material = Enum.Material.Neon
	key.CanCollide = false
	local light = Instance.new("PointLight")
	light.Range = 10
	light.Parent = key
end
local exit = block("Sortie", Vector3.new(8, 10, 1), Vector3.new(40, 6, 49), Color3.fromRGB(150, 20, 20), map)
exit:SetAttribute("Cles", 3)

local monster = Instance.new("Model")
monster.Name = "Monstre"
local root = block("HumanoidRootPart", Vector3.new(2, 2, 1), Vector3.new(30, 3, 30), Color3.new(0, 0, 0), monster)
root.Anchored = false
local head = block("Head", Vector3.new(2, 2, 2), Vector3.new(30, 5, 30), Color3.fromRGB(120, 0, 0), monster)
head.Anchored = false
local weld = Instance.new("WeldConstraint")
weld.Part0 = root
weld.Part1 = head
weld.Parent = root
local humanoid = Instance.new("Humanoid")
humanoid.RequiresNeck = false
humanoid.HipHeight = 2
humanoid.WalkSpeed = 12
humanoid.Parent = monster
monster.PrimaryPart = root
monster.Parent = map
map.Parent = workspace

local oldScript = ServerScriptService:FindFirstChild("HorreurJeu")
if oldScript then
	oldScript:Destroy()
end
local s = Instance.new("Script")
s.Name = "HorreurJeu"
s.Source = __SCRIPT__
s.Parent = ServerScriptService
return "Horreur posé : Workspace.Manoir, Lighting de nuit et ServerScriptService.HorreurJeu""#;

const HORROR_SCRIPT: &str = r#"local Players = game:GetService("Players")
local map = workspace:WaitForChild("Manoir")
local exit = map:WaitForChild("Sortie")
local monster = map:WaitForChild("Monstre")
local root = monster:WaitForChild("HumanoidRootPart")
local humanoid = monster:WaitForChild("Humanoid")
local found = 0

Players.PlayerAdded:Connect(function(player)
	local stats = Instance.new("Folder")
	stats.Name = "leaderstats"
	stats.Parent = player
	local keys = Instance.new("IntValue")
	keys.Name = "Clés"
	keys.Parent = stats
end)

for _, key in map:WaitForChild("Cles"):GetChildren() do
	key.Touched:Connect(function(hit)
		local player = Players:GetPlayerFromCharacter(hit.Parent)
		if player and key.Parent then
			key:Destroy()
			found += 1
			player.leaderstats["Clés"].Value += 1
			if found >= exit:GetAttribute("Cles") then
				exit.Color = Color3.fromRGB(60, 220, 90)
				exit.Transparency = 0.6
				exit.CanCollide = false
			end
		end
	end)
end

exit.Touched:Connect(function(hit)
	local player = Players:GetPlayerFromCharacter(hit.Parent)
	if player and not exit.CanCollide then
		print(player.Name .. " s'est échappé !")
	end
end)

root.Touched:Connect(function(hit)
	local victim = hit.Parent and hit.Parent:FindFirstChildOfClass("Humanoid")
	if victim and victim ~= humanoid then
		victim.Health = 0
	end
end)

root:SetNetworkOwner(nil)
while true do
	local target, best = nil, math.huge
	for _, player in Players:GetPlayers() do
		local char = player.Character
		local hrp = char and char:FindFirstChild("HumanoidRootPart")
		local hum = char and char:FindFirstChildOfClass("Humanoid")
		if hrp and hum and hum.Health > 0 then
			local d = (hrp.Position - root.Position).Magnitude
			if d < best then
				target, best = hrp, d
			end
		end
	end
	if target then
		humanoid:MoveTo(target.Position)
	end
	task.wait(0.3)
end
"#;

const RACE_PLAN: &str = "Genre : course à pied
Boucle de jeu : courir sur la piste en boucle, passer les checkpoints dans l'ordre, boucler le tour le plus vite possible.
Écrans : tours et meilleur temps dans le classement (leaderstats).
Objets : piste rectangulaire, ligne de départ/arrivée, 3 checkpoints, plaques de vitesse jaunes.
Règles : un tour compte seulement si les 3 checkpoints sont passés dans l'ordre ; le chrono repart à chaque passage de la ligne ; une plaque double la vitesse pendant 3 s.";

const RACE_BUILD: &str = r#"local ServerScriptService = game:GetService("ServerScriptService")
local old = workspace:FindFirstChild("Course")
if old then
	old:Destroy()
end
local race = Instance.new("Folder")
race.Name = "Course"
local checkpoints = Instance.new("Folder")
checkpoints.Name = "Checkpoints"
checkpoints.Parent = race
local boosts = Instance.new("Folder")
boosts.Name = "Bonus"
boosts.Parent = race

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

local ROAD = Color3.fromRGB(60, 60, 65)
block("Herbe", Vector3.new(200, 1, 160), Vector3.new(0, -0.5, 0), Color3.fromRGB(80, 150, 70), race)
block("PisteSud", Vector3.new(136, 1, 16), Vector3.new(0, 0.5, -40), ROAD, race)
block("PisteNord", Vector3.new(136, 1, 16), Vector3.new(0, 0.5, 40), ROAD, race)
block("PisteEst", Vector3.new(16, 1, 96), Vector3.new(60, 0.5, 0), ROAD, race)
block("PisteOuest", Vector3.new(16, 1, 96), Vector3.new(-60, 0.5, 0), ROAD, race)

local function gate(name, size, pos, color, parent)
	local g = block(name, size, pos, color, parent)
	g.CanCollide = false
	g.Transparency = 0.7
	return g
end
gate("Arrivee", Vector3.new(1, 8, 16), Vector3.new(0, 5, -40), Color3.new(1, 1, 1), race)
gate("1", Vector3.new(16, 8, 1), Vector3.new(60, 5, 0), Color3.fromRGB(60, 160, 255), checkpoints)
gate("2", Vector3.new(1, 8, 16), Vector3.new(0, 5, 40), Color3.fromRGB(60, 160, 255), checkpoints)
gate("3", Vector3.new(16, 8, 1), Vector3.new(-60, 5, 0), Color3.fromRGB(60, 160, 255), checkpoints)

for i, pos in { Vector3.new(30, 1.1, -40), Vector3.new(60, 1.1, 25), Vector3.new(-30, 1.1, 40) } do
	local b = block("Bonus" .. i, Vector3.new(6, 0.2, 6), pos, Color3.fromRGB(255, 220, 40), boosts)
	b.Material = Enum.Material.Neon
	b.CanCollide = false
end

local spawn = Instance.new("SpawnLocation")
spawn.Size = Vector3.new(6, 1, 6)
spawn.Position = Vector3.new(-20, 1.5, -40)
spawn.Anchored = true
spawn.Parent = race
race.Parent = workspace

local oldScript = ServerScriptService:FindFirstChild("CourseJeu")
if oldScript then
	oldScript:Destroy()
end
local s = Instance.new("Script")
s.Name = "CourseJeu"
s.Source = __SCRIPT__
s.Parent = ServerScriptService
return "Course posée : Workspace.Course et ServerScriptService.CourseJeu""#;

const RACE_SCRIPT: &str = r#"local Players = game:GetService("Players")
local race = workspace:WaitForChild("Course")
local checkpoints = race:WaitForChild("Checkpoints")
local COUNT = #checkpoints:GetChildren()
local state = {}

local function playerFrom(hit)
	local player = Players:GetPlayerFromCharacter(hit.Parent)
	return player, player and state[player]
end

Players.PlayerAdded:Connect(function(player)
	local stats = Instance.new("Folder")
	stats.Name = "leaderstats"
	stats.Parent = player
	local laps = Instance.new("IntValue")
	laps.Name = "Tours"
	laps.Parent = stats
	local best = Instance.new("NumberValue")
	best.Name = "Record"
	best.Parent = stats
	state[player] = { nextCp = 1, start = nil }
	player.CharacterAdded:Connect(function()
		state[player] = { nextCp = 1, start = nil }
	end)
end)

Players.PlayerRemoving:Connect(function(player)
	state[player] = nil
end)

race:WaitForChild("Arrivee").Touched:Connect(function(hit)
	local player, st = playerFrom(hit)
	if not st then
		return
	end
	if st.start and st.nextCp > COUNT then
		local lap = math.floor((os.clock() - st.start) * 100) / 100
		local stats = player.leaderstats
		stats.Tours.Value += 1
		if stats.Record.Value == 0 or lap < stats.Record.Value then
			stats.Record.Value = lap
		end
		print(player.Name .. " : tour en " .. lap .. " s")
	end
	if not st.start or st.nextCp > COUNT then
		st.start = os.clock()
		st.nextCp = 1
	end
end)

for _, cp in checkpoints:GetChildren() do
	local n = tonumber(cp.Name)
	cp.Touched:Connect(function(hit)
		local _, st = playerFrom(hit)
		if st and st.start and st.nextCp == n then
			st.nextCp = n + 1
		end
	end)
end

for _, pad in race:WaitForChild("Bonus"):GetChildren() do
	pad.Touched:Connect(function(hit)
		local humanoid = hit.Parent and hit.Parent:FindFirstChildOfClass("Humanoid")
		if humanoid and humanoid.WalkSpeed < 32 then
			humanoid.WalkSpeed = 32
			task.delay(3, function()
				humanoid.WalkSpeed = 16
			end)
		end
	end)
end
"#;

const COMBAT_PLAN: &str = "Genre : combat (arène, chacun pour soi)
Boucle de jeu : apparaître avec une épée, frapper les autres joueurs, réapparaître après la mort, viser le plus de kills.
Écrans : kills et morts dans le classement (leaderstats), barre de vie.
Objets : une arène fermée, 4 points d'apparition, une épée donnée à chaque apparition.
Règles : 100 points de vie ; un coup d'épée enlève 25 ; le dernier à frapper gagne le kill ; réapparition après 3 s.";

const COMBAT_BUILD: &str = r#"local ServerScriptService = game:GetService("ServerScriptService")
local ServerStorage = game:GetService("ServerStorage")
local old = workspace:FindFirstChild("Arene")
if old then
	old:Destroy()
end
local arena = Instance.new("Model")
arena.Name = "Arene"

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

block("Sol", Vector3.new(80, 1, 80), Vector3.new(0, 0.5, 0), Color3.fromRGB(180, 160, 120), arena)
local WALL = Color3.fromRGB(110, 90, 70)
block("MurN", Vector3.new(80, 10, 2), Vector3.new(0, 6, 40), WALL, arena)
block("MurS", Vector3.new(80, 10, 2), Vector3.new(0, 6, -40), WALL, arena)
block("MurE", Vector3.new(2, 10, 80), Vector3.new(40, 6, 0), WALL, arena)
block("MurO", Vector3.new(2, 10, 80), Vector3.new(-40, 6, 0), WALL, arena)
block("Pilier", Vector3.new(6, 8, 6), Vector3.new(0, 5, 0), WALL, arena)
for i, pos in { Vector3.new(30, 1.5, 30), Vector3.new(-30, 1.5, 30), Vector3.new(30, 1.5, -30), Vector3.new(-30, 1.5, -30) } do
	local spawn = Instance.new("SpawnLocation")
	spawn.Name = "Apparition" .. i
	spawn.Size = Vector3.new(6, 1, 6)
	spawn.Position = pos
	spawn.Anchored = true
	spawn.Duration = 3
	spawn.Parent = arena
end
arena.Parent = workspace

local oldSword = ServerStorage:FindFirstChild("Epee")
if oldSword then
	oldSword:Destroy()
end
local sword = Instance.new("Tool")
sword.Name = "Epee"
local handle = block("Handle", Vector3.new(0.4, 4, 0.4), Vector3.new(0, 0, 0), Color3.fromRGB(200, 200, 210), sword)
handle.Anchored = false
handle.CanCollide = false
sword.Grip = CFrame.new(0, -1.5, 0)
sword.Parent = ServerStorage

local oldScript = ServerScriptService:FindFirstChild("CombatJeu")
if oldScript then
	oldScript:Destroy()
end
local s = Instance.new("Script")
s.Name = "CombatJeu"
s.Source = __SCRIPT__
s.Parent = ServerScriptService
return "Combat posé : Workspace.Arene, ServerStorage.Epee et ServerScriptService.CombatJeu""#;

const COMBAT_SCRIPT: &str = r#"local Players = game:GetService("Players")
local ServerStorage = game:GetService("ServerStorage")
local DAMAGE = 25
Players.RespawnTime = 3

local function giveSword(player, character)
	local sword = ServerStorage:WaitForChild("Epee"):Clone()
	local swinging, hits = false, {}
	sword.Activated:Connect(function()
		if swinging then
			return
		end
		swinging, hits = true, {}
		sword.Grip = CFrame.new(0, -1.5, 0) * CFrame.Angles(math.rad(-90), 0, 0)
		task.wait(0.4)
		sword.Grip = CFrame.new(0, -1.5, 0)
		swinging = false
	end)
	sword.Handle.Touched:Connect(function(hit)
		local victim = hit.Parent and hit.Parent:FindFirstChildOfClass("Humanoid")
		if swinging and victim and hit.Parent ~= character and not hits[victim] and victim.Health > 0 then
			hits[victim] = true
			victim:SetAttribute("DernierCoup", player.UserId)
			victim:TakeDamage(DAMAGE)
		end
	end)
	sword.Parent = player:WaitForChild("Backpack")
end

Players.PlayerAdded:Connect(function(player)
	local stats = Instance.new("Folder")
	stats.Name = "leaderstats"
	stats.Parent = player
	local kills = Instance.new("IntValue")
	kills.Name = "Kills"
	kills.Parent = stats
	local deaths = Instance.new("IntValue")
	deaths.Name = "Morts"
	deaths.Parent = stats
	player.CharacterAdded:Connect(function(character)
		local humanoid = character:WaitForChild("Humanoid")
		humanoid.MaxHealth = 100
		humanoid.Health = 100
		humanoid.Died:Connect(function()
			deaths.Value += 1
			local killer = Players:GetPlayerByUserId(humanoid:GetAttribute("DernierCoup") or 0)
			if killer and killer ~= player then
				killer.leaderstats.Kills.Value += 1
			end
		end)
		giveSword(player, character)
	end)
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
        assert!(template("Obby").is_some() && template("Combat").is_some() && template("Rien").is_none());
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
