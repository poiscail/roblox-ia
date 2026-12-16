//! Agent Traduction : traduit les textes de l'interface (StarterGui) et la description du jeu.
//!
//! On réutilise le système de Roblox : une LocalizationTable rangée dans LocalizationService est
//! appliquée toute seule aux GuiObject (AutoLocalize), selon la langue du joueur. L'agent la remplit.
//! La traduction automatique gratuite de Roblox (Creator Dashboard > Localisation) reste possible en plus.

use crate::ai::{self, AiConfig};
use crate::bridge::Bridge;
use crate::mcp::Mcp;
use serde_json::{json, Map, Value};

/// Langues proposées par défaut (codes Roblox).
pub const DEFAULT_LANGS: &str = "en, es, pt, de";

/// Nom de la table créée dans LocalizationService (remplacée à chaque passage).
const TABLE: &str = "RobloxIA_Traductions";

/// Luau qui liste les textes uniques des interfaces de StarterGui, en JSON.
const TEXTS_LUAU: &str = r#"local seen, list = {}, {}
for _, o in game:GetService("StarterGui"):GetDescendants() do
	if (o:IsA("TextLabel") or o:IsA("TextButton") or o:IsA("TextBox")) and o.Text:match("%a") and not seen[o.Text] then
		seen[o.Text] = true
		table.insert(list, o.Text)
		if #list >= 150 then break end
	end
end
return game:GetService("HttpService"):JSONEncode(list)"#;

const PROMPT: &str = "Tu es l'agent Traduction d'un studio Roblox. Traduis chaque texte dans les langues demandées \
    (codes de langue Roblox). Garde le ton d'un jeu vidéo, les textes courts, les nombres, les emojis et les {variables} tels quels. \
    Réponds UNIQUEMENT en JSON : {\"texte d'origine\": {\"en\": \"...\", \"es\": \"...\"}, ...}.";

pub struct Traduction {
    /// Ce que Studio a répondu pour l'interface (ou pourquoi c'est sauté).
    pub ui: Result<String, String>,
    /// Description traduite : (code langue, texte).
    pub description: Vec<(String, String)>,
}

/// "en, ES ; pt" -> ["en", "es", "pt"].
pub fn parse_langs(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for l in text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let l = l.trim().to_lowercase();
        if !l.is_empty() && !out.contains(&l) {
            out.push(l);
        }
    }
    out
}

/// Fait traduire `texts` par l'IA : texte -> (langue -> traduction).
fn translate(cfg: &AiConfig, texts: &[String], langs: &[String]) -> Result<Map<String, Value>, String> {
    let ask = format!("Langues : {}\nTextes : {}", langs.join(", "), json!(texts));
    let messages = [json!({ "role": "system", "content": PROMPT }), json!({ "role": "user", "content": ask })];
    let reply = ai::chat(cfg, &messages)?;
    parse_reply(&reply)
}

/// Garde l'objet JSON de la réponse, même entouré de texte ou de ```.
fn parse_reply(reply: &str) -> Result<Map<String, Value>, String> {
    let start = reply.find('{').ok_or("l'IA n'a pas renvoyé de JSON")?;
    let end = reply.rfind('}').ok_or("l'IA n'a pas renvoyé de JSON")?;
    match serde_json::from_str(&reply[start..=end]) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Err("JSON de l'IA illisible".into()),
    }
}

/// Luau qui (re)crée la LocalizationTable avec les traductions.
pub fn table_luau(map: &Map<String, Value>) -> String {
    let entries: Vec<Value> = map
        .iter()
        .map(|(source, values)| json!({ "Key": "", "Source": source, "Context": "", "Example": "", "Values": values }))
        .collect();
    // Chaîne longue Luau : on choisit un niveau de = absent du JSON.
    let data = Value::Array(entries).to_string();
    let eq = (0..).map(|n| "=".repeat(n)).find(|e| !data.contains(&format!("]{e}]"))).unwrap();
    format!(
        r#"local LS = game:GetService("LocalizationService")
local old = LS:FindFirstChild("{TABLE}")
if old then old:Destroy() end
local t = Instance.new("LocalizationTable")
t.Name = "{TABLE}"
t.SourceLocaleId = "fr-fr"
t:SetEntries(game:GetService("HttpService"):JSONDecode([{eq}[{data}]{eq}]))
t.Parent = LS
return #t:GetEntries() .. " textes traduits""#
    )
}

/// Lance du Luau dans Studio (MCP officiel, sinon plugin).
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

/// Traduit l'interface ouverte dans Studio.
fn translate_ui(cfg: &AiConfig, langs: &[String], bridge: &Bridge, mcp: &Option<Mcp>) -> Result<String, String> {
    let raw = run(bridge, mcp, TEXTS_LUAU)?;
    // Le MCP peut entourer la valeur de texte : on garde la liste JSON.
    let list = &raw[raw.find('[').unwrap_or(0)..=raw.rfind(']').unwrap_or(raw.len().saturating_sub(1))];
    let texts: Vec<String> = serde_json::from_str(list).map_err(|_| format!("liste des textes illisible : {raw}"))?;
    if texts.is_empty() {
        return Ok("aucun texte dans StarterGui".into());
    }
    let map = translate(cfg, &texts, langs)?;
    run(bridge, mcp, &table_luau(&map))
}

/// L'agent complet : interface (si Studio répond) + description (si elle n'est pas vide).
pub fn run_agent(cfg: &AiConfig, langs: &[String], description: &str, bridge: &Bridge, mcp: &Option<Mcp>) -> Traduction {
    let ui = translate_ui(cfg, langs, bridge, mcp);
    let mut desc = vec![];
    if !description.trim().is_empty() {
        if let Ok(map) = translate(cfg, &[description.trim().to_string()], langs) {
            if let Some(Value::Object(values)) = map.values().next() {
                desc = langs.iter().filter_map(|l| Some((l.clone(), values.get(l)?.as_str()?.to_string()))).collect();
            }
        }
    }
    Traduction { ui, description: desc }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn langs_are_parsed() {
        assert_eq!(parse_langs("en, ES ; pt en"), ["en", "es", "pt"]);
    }

    #[test]
    fn reply_is_parsed() {
        let m = parse_reply("Voilà :\n```json\n{\"Jouer\": {\"en\": \"Play\"}}\n```").unwrap();
        assert_eq!(m["Jouer"]["en"], "Play");
        assert!(parse_reply("pas de json").is_err());
    }

    #[test]
    fn table_script_is_valid_luau() {
        let m = parse_reply(r#"{"Jouer": {"en": "Play"}, "a]]b": {"en": "x"}}"#).unwrap();
        let code = table_luau(&m);
        assert!(code.contains("[=["), "niveau de = choisi pour éviter ]]");
        ai::check_syntax(&code).unwrap();
        ai::check_syntax(TEXTS_LUAU).unwrap();
    }

    #[test]
    fn agent_with_fake_studio() {
        // Studio absent : l'interface est sautée proprement, sans appel à l'IA.
        let r = run_agent(&AiConfig::default(), &parse_langs("en"), "", &Bridge::with_token("t".into()), &None);
        assert!(r.ui.is_err());
        assert!(r.description.is_empty());
    }

    #[test]
    #[ignore] // appelle la vraie IA : cargo test live_translate -- --ignored
    fn live_translate() {
        let m = translate(&AiConfig::default(), &["Jouer".into(), "Boutique".into()], &parse_langs("en, es")).unwrap();
        println!("{m:?}");
        ai::check_syntax(&table_luau(&m)).unwrap();
    }
}
