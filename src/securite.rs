//! Agent Sécurité : cherche les failles anti-triche dans les scripts de la place, puis les fait corriger par l'IA.
//!
//! Règles inspirées des scanners de la communauté Roblox (GameTree, ShieldScan, BeeScan : require(id) caché,
//! loadstring, getfenv) et du guide « Security tactics and cheat mitigation » de Roblox
//! (ne jamais croire une valeur venant du client).

use crate::ai::{self, AiConfig};
use crate::mcp::Mcp;
use serde::Deserialize;

/// Luau qui renvoie tous les scripts (chemin, classe, source) en JSON, sans nos sauvegardes.
const SCRIPTS_LUAU: &str = r#"local out = {}
local skip = game:GetService("ServerStorage"):FindFirstChild("RobloxIA_Sauvegardes")
for _, s in game:GetDescendants() do
	if s:IsA("LuaSourceContainer") and not (skip and s:IsDescendantOf(skip)) then
		local ok, src = pcall(function() return s.Source end)
		if ok and #out < 200 then
			table.insert(out, { path = s:GetFullName(), class = s.ClassName, source = string.sub(src, 1, 20000) })
		end
	end
end
return game:GetService("HttpService"):JSONEncode(out)"#;

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Script {
    pub path: String,
    pub class: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub path: String,
    /// Grave : backdoor possible ou argent modifiable.
    pub severe: bool,
    pub text: String,
}

/// Lit les scripts de la place ouverte dans Studio.
pub fn read_scripts(mcp: &Mcp) -> Result<Vec<Script>, String> {
    let out = mcp.run_luau(SCRIPTS_LUAU)?;
    let start = out.find('[').ok_or("Studio n'a pas renvoyé la liste des scripts")?;
    serde_json::from_str(&out[start..out.rfind(']').unwrap_or(out.len() - 1) + 1]).map_err(|e| format!("liste des scripts illisible : {e}"))
}

/// Cherche les failles connues dans chaque script.
pub fn audit(scripts: &[Script]) -> Vec<Issue> {
    let mut issues = vec![];
    for s in scripts {
        let src = &s.source;
        let mut add = |severe: bool, text: &str| issues.push(Issue { path: s.path.clone(), severe, text: text.into() });
        // Backdoors des modèles gratuits.
        if has_require_id(src) {
            add(true, "require(nombre) : charge du code depuis un module externe (backdoor classique des modèles gratuits)");
        }
        if src.contains("loadstring") {
            add(true, "loadstring : exécute du texte comme du code");
        }
        if src.contains("getfenv") || src.contains("setfenv") {
            add(true, "getfenv/setfenv : souvent utilisé pour cacher du code malveillant");
        }
        let client = s.class == "LocalScript" || (s.class == "Script" && src.contains("RunContext.Client"));
        if client && src.contains("leaderstats") && (src.contains(".Value =") || src.contains(".Value +=") || src.contains(".Value -=")) {
            add(true, "un script client change les leaderstats : l'argent doit être changé par le serveur seulement");
        }
        for (event, name) in [("OnServerEvent", "RemoteEvent"), ("OnServerInvoke", "RemoteFunction")] {
            if !src.contains(event) {
                continue;
            }
            if !(src.contains("typeof(") || src.contains("type(")) {
                add(false, &format!("{name} : les valeurs envoyées par le client ne sont pas vérifiées (typeof)"));
            }
            if (src.contains(".Value +=") || src.contains(".Value =")) && takes_amount(src) {
                add(true, &format!("{name} : un montant venant du client semble changer une valeur (argent, score)"));
            }
            if !(src.contains("os.clock") || src.contains("tick()") || src.contains("time()")) {
                add(false, &format!("{name} : pas de délai minimum entre deux messages (spam possible)"));
            }
        }
    }
    issues
}

/// `require(1234567)` ou `require(0x…)`, mais pas `require(script.Module)`.
fn has_require_id(src: &str) -> bool {
    src.match_indices("require").any(|(i, _)| {
        let rest = src[i + 7..].trim_start().trim_start_matches('(').trim_start();
        rest.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// Le gestionnaire reçoit un paramètre nommé comme un montant (amount, prix, montant…).
fn takes_amount(src: &str) -> bool {
    let low = src.to_lowercase();
    low.match_indices("function(").any(|(i, _)| {
        let params = low[i + 9..].split(')').next().unwrap_or("");
        params.contains("player") && ["amount", "montant", "prix", "price", "money", "argent", "coins", "cash", "value"].iter().any(|w| params.contains(w))
    })
}

const FIX: &str = "Tu es l'agent SÉCURITÉ d'un jeu Roblox. Corrige les failles anti-triche de ce script sans changer ce qu'il fait : \
    le serveur décide de tout (prix, gains, scores) et ne croit aucune valeur du client ; vérifie chaque argument reçu \
    (typeof, bornes, joueur vivant) ; ajoute un délai minimum par joueur (os.clock) ; supprime require(nombre), loadstring, \
    getfenv/setfenv ; l'argent n'est changé que côté serveur. \
    Réponds UNIQUEMENT avec un bloc ```lua contenant le NOUVEAU code complet du script (son Source), rien d'autre.";

/// Fait réécrire un script par l'IA. Renvoie le nouveau Source, vérifié par l'analyseur Luau.
pub fn fix_source(cfg: &AiConfig, script: &Script, issues: &[&Issue]) -> Result<String, String> {
    let list: Vec<&str> = issues.iter().map(|i| i.text.as_str()).collect();
    let ask = format!("Script {} ({})\nProblèmes : {}\n```lua\n{}\n```", script.path, script.class, list.join(" ; "), script.source);
    let code = ai::extract_code(&ai::chat(cfg, &[ai::msg("system", FIX), ai::msg("user", &ask)])?);
    ai::check_syntax(&code).map_err(|e| format!("code corrigé invalide : {e}"))?;
    Ok(code)
}

/// Luau qui remplace le Source du script dont le chemin complet est `path`.
pub fn set_source_luau(path: &str, source: &str) -> String {
    let long = |t: &str| {
        let eq = (0..).map(|n| "=".repeat(n)).find(|e| !t.contains(&format!("]{e}]"))).unwrap();
        format!("[{eq}[{t}]{eq}]")
    };
    format!(
        "local PATH = {}\nlocal SOURCE = {}\nfor _, s in game:GetDescendants() do\n\tif s:IsA(\"LuaSourceContainer\") and s:GetFullName() == PATH then\n\t\ts.Source = SOURCE\n\t\treturn \"corrigé : \" .. PATH\n\tend\nend\nerror(\"script introuvable : \" .. PATH)",
        long(path),
        // Le premier saut de ligne d'une chaîne longue est ignoré par Luau : on en met un pour garder le texte tel quel.
        long(&format!("\n{source}"))
    )
}

/// Corrige tous les scripts qui ont un problème. Copie la place avant (annulable dans Historique).
pub fn fix_all(cfg: &AiConfig, mcp: &Mcp, scripts: &[Script], issues: &[Issue]) -> (Vec<String>, String) {
    let backup = crate::sauvegarde::snapshot(mcp).unwrap_or_default();
    let mut log = vec![];
    for s in scripts {
        let mine: Vec<&Issue> = issues.iter().filter(|i| i.path == s.path).collect();
        if mine.is_empty() {
            continue;
        }
        match fix_source(cfg, s, &mine).and_then(|code| mcp.run_luau(&set_source_luau(&s.path, &code))) {
            Ok(out) => log.push(format!("✔ {out}")),
            Err(e) => log.push(format!("✘ {} : {e}", s.path)),
        }
    }
    (log, backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(class: &str, source: &str) -> Script {
        Script { path: "ServerScriptService.Test".into(), class: class.into(), source: source.into() }
    }

    #[test]
    fn finds_issues() {
        let bad = s("Script", "require(4875632)\nev.OnServerEvent:Connect(function(player, amount)\n player.leaderstats.Coins.Value += amount\nend)");
        let found = audit(&[bad]);
        assert!(found.iter().any(|i| i.severe && i.text.starts_with("require")));
        assert!(found.iter().any(|i| i.severe && i.text.contains("montant")));
        assert!(found.iter().any(|i| i.text.contains("typeof")));
        let good = s(
            "Script",
            "local m = require(script.Parent.Module)\nev.OnServerEvent:Connect(function(player, item)\n if typeof(item) ~= \"string\" then return end\n local t = os.clock()\nend)",
        );
        assert!(audit(&[good]).is_empty());
        assert!(audit(&[s("LocalScript", "p.leaderstats.Coins.Value = 999")]).iter().any(|i| i.severe));
    }

    #[test]
    fn set_source_is_valid_luau() {
        let code = set_source_luau("ServerScriptService.Eco_IA", "print(\"]]\")\nlocal t = [[x]]");
        assert_eq!(ai::check_syntax(&code), Ok(()));
        assert_eq!(ai::check_syntax(SCRIPTS_LUAU), Ok(()));
        assert!(ai::lint(SCRIPTS_LUAU).is_empty(), "{:?}", ai::lint(SCRIPTS_LUAU));
    }
}
