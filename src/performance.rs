//! Agent Performance : mesure ce qui fait ramer la place (pièces, scripts, lumières, mémoire)
//! et l'allège avec les réglages conseillés par Roblox (« Improve performance » de la doc officielle) :
//! StreamingEnabled, ombres des petites pièces, RenderFidelity automatique, décor ancré.

use crate::mcp::Mcp;
use serde::Deserialize;

/// Luau qui compte ce qui pèse dans la place, en JSON.
const MEASURE_LUAU: &str = r#"local m = { parts = 0, unanchored = 0, meshes = 0, unions = 0, scripts = 0, lights = 0, effects = 0,
	shadows = 0, instances = 0, heavy = {} }
local skip = game:GetService("ServerStorage"):FindFirstChild("RobloxIA_Sauvegardes")
for _, o in game:GetDescendants() do
	if skip and o:IsDescendantOf(skip) then continue end
	m.instances += 1
	if o:IsA("BasePart") and o:IsDescendantOf(workspace) then
		m.parts += 1
		if not o.Anchored then m.unanchored += 1 end
		if o:IsA("MeshPart") then m.meshes += 1 end
		if o:IsA("UnionOperation") then m.unions += 1 end
		if o.CastShadow and o.Size.Magnitude < 4 then m.shadows += 1 end
	elseif o:IsA("Script") or o:IsA("LocalScript") then
		m.scripts += 1
	elseif o:IsA("Light") then
		m.lights += 1
	elseif o:IsA("ParticleEmitter") or o:IsA("Beam") or o:IsA("Trail") or o:IsA("Fire") or o:IsA("Smoke") then
		m.effects += 1
	end
end
for _, c in workspace:GetChildren() do
	if c:IsA("Model") or c:IsA("Folder") then
		table.insert(m.heavy, { name = c.Name, count = #c:GetDescendants() })
	end
end
table.sort(m.heavy, function(a, b) return a.count > b.count end)
while #m.heavy > 5 do table.remove(m.heavy) end
m.streaming = workspace.StreamingEnabled
local ok, mem = pcall(function() return game:GetService("Stats"):GetTotalMemoryUsageMb() end)
m.memory = ok and math.floor(mem) or 0
return game:GetService("HttpService"):JSONEncode(m)"#;

/// Luau qui allège la place. Tout est réversible (copie avant, page Historique).
pub const OPTIMIZE_LUAU: &str = r#"local done = {}
if not workspace.StreamingEnabled then
	workspace.StreamingEnabled = true
	table.insert(done, "streaming activé")
end
local shadows, fidelity, anchored = 0, 0, 0
local map = workspace:FindFirstChild("Map_IA")
for _, o in workspace:GetDescendants() do
	if o:IsA("BasePart") then
		if o.CastShadow and o.Size.Magnitude < 4 then
			o.CastShadow = false
			shadows += 1
		end
		if o:IsA("MeshPart") and o.RenderFidelity ~= Enum.RenderFidelity.Automatic then
			o.RenderFidelity = Enum.RenderFidelity.Automatic
			fidelity += 1
		end
		-- Le décor de l'agent Map ne bouge pas : ancré, il ne coûte rien à la physique.
		if map and o:IsDescendantOf(map) and not o.Anchored then
			o.Anchored = true
			anchored += 1
		end
	end
end
table.insert(done, shadows .. " petites ombres coupées")
table.insert(done, fidelity .. " maillages en détail automatique")
table.insert(done, anchored .. " pièces du décor ancrées")
return table.concat(done, ", ")"#;

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Heavy {
    pub name: String,
    pub count: u64,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Mesure {
    pub parts: u64,
    pub unanchored: u64,
    pub meshes: u64,
    pub unions: u64,
    pub scripts: u64,
    pub lights: u64,
    pub effects: u64,
    pub shadows: u64,
    pub instances: u64,
    pub heavy: Vec<Heavy>,
    pub streaming: bool,
    pub memory: u64,
}

pub fn measure(mcp: &Mcp) -> Result<Mesure, String> {
    let out = mcp.run_luau(MEASURE_LUAU)?;
    let start = out.find('{').ok_or("Studio n'a pas renvoyé de mesure")?;
    serde_json::from_str(&out[start..=out.rfind('}').unwrap_or(start)]).map_err(|e| format!("mesure illisible : {e}"))
}

/// Conseils d'après la mesure. Seuils tirés des recommandations Roblox pour mobile.
pub fn advice(m: &Mesure) -> Vec<String> {
    let mut a = vec![];
    if !m.streaming && m.parts > 2000 {
        a.push("Active StreamingEnabled : les joueurs ne chargent que ce qui est près d'eux.".into());
    }
    if m.parts > 10_000 {
        a.push(format!("{} pièces : trop pour un téléphone (vise moins de 10 000). Supprime ou regroupe du décor.", m.parts));
    }
    if m.unanchored > 500 {
        a.push(format!("{} pièces non ancrées : la physique les calcule toutes. Ancre ce qui ne bouge pas.", m.unanchored));
    }
    if m.shadows > 200 {
        a.push(format!("{} petites pièces font une ombre : coupe CastShadow, ça ne se voit pas.", m.shadows));
    }
    if m.unions > 200 {
        a.push(format!("{} unions : elles sont lourdes, préfère des MeshPart.", m.unions));
    }
    if m.lights > 30 {
        a.push(format!("{} lumières : garde-en moins de 30, chacune coûte cher.", m.lights));
    }
    if m.effects > 100 {
        a.push(format!("{} effets (particules, rayons) : réduis-les ou baisse leur Rate.", m.effects));
    }
    if m.scripts > 150 {
        a.push(format!("{} scripts : regroupe ceux qui font la même chose (un script pour toutes les pièces pareilles).", m.scripts));
    }
    if let Some(h) = m.heavy.first().filter(|h| h.count > 5000) {
        a.push(format!("« {} » contient {} objets : c'est le plus lourd, allège-le en premier.", h.name, h.count));
    }
    if a.is_empty() {
        a.push("Rien de lourd : la place est légère.".into());
    }
    a
}

/// Allège la place après une copie de sauvegarde. Renvoie (résumé, ID de la sauvegarde).
pub fn optimize(mcp: &Mcp) -> Result<(String, String), String> {
    let backup = crate::sauvegarde::snapshot(mcp).unwrap_or_default();
    mcp.run_luau(OPTIMIZE_LUAU).map(|out| (out, backup))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{check_syntax, lint};

    #[test]
    fn luau_is_valid() {
        for code in [MEASURE_LUAU, OPTIMIZE_LUAU] {
            assert_eq!(check_syntax(code), Ok(()));
            assert!(lint(code).is_empty(), "{:?}", lint(code));
        }
    }

    #[test]
    fn advice_from_numbers() {
        let light = Mesure { parts: 300, streaming: true, ..Default::default() };
        assert_eq!(advice(&light), ["Rien de lourd : la place est légère."]);
        let heavy = Mesure { parts: 20_000, unanchored: 900, shadows: 500, heavy: vec![Heavy { name: "Map_IA".into(), count: 9000 }], ..Default::default() };
        let a = advice(&heavy);
        assert!(a.len() >= 4 && a.iter().any(|l| l.contains("StreamingEnabled")) && a.iter().any(|l| l.contains("Map_IA")));
        let m: Mesure = serde_json::from_str(r#"{"parts":5,"heavy":[{"name":"A","count":3}],"streaming":true}"#).unwrap();
        assert_eq!((m.parts, m.heavy[0].count), (5, 3));
    }
}
