//! Client du serveur MCP officiel de Roblox Studio (`%LOCALAPPDATA%\Roblox\mcp.bat`, en stdio),
//! via la crate officielle `rmcp`. Studio ne publie pas les paramètres de ses outils :
//! on les lit dans leur schéma (tools/list) au lieu de les deviner.
//! Marche aussi avec l'ancien serveur open source (outils run_code, start_stop_play…).

use rmcp::model::{CallToolRequestParams, CallToolResult, Tool};
use rmcp::service::RunningService;
use rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt};
use serde_json::{json, Map, Value};
use std::time::Duration;

/// Le lanceur que Studio installe quand « Enable Studio as MCP server » est actif.
pub fn bat_path() -> Option<std::path::PathBuf> {
    let p = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Roblox").join("mcp.bat");
    p.exists().then_some(p)
}

pub struct Mcp {
    rt: tokio::runtime::Runtime,
    client: RunningService<RoleClient, ()>,
    tools: Vec<Tool>,
    studio_id: Option<Value>,
}

impl Mcp {
    /// Le serveur intégré à Studio, s'il est installé.
    pub fn connect_official() -> Result<Self, String> {
        let bat = bat_path().ok_or("serveur MCP de Studio absent (Studio non installé ou option désactivée)")?;
        Self::connect("cmd.exe", &["/c".to_string(), bat.display().to_string()])
    }

    pub fn connect(program: &str, args: &[String]) -> Result<Self, String> {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().map_err(|e| e.to_string())?;
        // 30 s max : si Studio est fermé ou bloqué, on le dit au lieu d'attendre à vie.
        let (client, tools) = rt.block_on(async {
            tokio::time::timeout(Duration::from_secs(30), async {
            let cmd = tokio::process::Command::new(program).configure(|c| {
                c.args(args);
                #[cfg(windows)]
                c.creation_flags(0x0800_0000); // pas de fenêtre console
            });
            let client = ().serve(TokioChildProcess::new(cmd).map_err(|e| e.to_string())?).await.map_err(|e| e.to_string())?;
            let tools = client.list_all_tools().await.map_err(|e| e.to_string())?;
            Ok::<_, String>((client, tools))
            })
            .await
            .map_err(|_| "le serveur MCP de Studio ne répond pas (Studio ouvert ?)".to_string())?
        })?;
        let mut mcp = Self { rt, client, tools, studio_id: None };
        // Serveur intégré : chaque outil demande quel Studio viser.
        if mcp.find(&["list_roblox_studios"]).is_some() {
            // Juste après le lancement de mcp.bat, Studio n'est pas encore relié au serveur :
            // la première liste est vide ({"studios":[]}). On réessaie quelques secondes.
            let mut out = String::new();
            for _ in 0..8 {
                out = mcp.call("list_roblox_studios", Map::new())?;
                mcp.studio_id = serde_json::from_str::<Value>(&out).ok().as_ref().and_then(find_id);
                if mcp.studio_id.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            if mcp.studio_id.is_none() {
                return Err(if out.contains("[]") {
                    "ouvre Roblox Studio (avec une place) pour que l'appli s'y connecte".to_string()
                } else {
                    format!("aucun Studio ouvert trouvé par le serveur MCP : {out}")
                });
            }
        }
        Ok(mcp)
    }

    fn find(&self, names: &[&str]) -> Option<&Tool> {
        names.iter().find_map(|n| self.tools.iter().find(|t| t.name == *n))
    }

    /// Appelle un outil et renvoie son texte ; une erreur de l'outil devient Err.
    pub fn call(&self, name: &str, args: Map<String, Value>) -> Result<String, String> {
        let r = self.call_raw(name, args)?;
        let text = r.content.iter().filter_map(|c| c.as_text().map(|t| t.text.clone())).collect::<Vec<_>>().join("\n");
        if r.is_error == Some(true) {
            Err(text)
        } else {
            Ok(text)
        }
    }

    fn call_raw(&self, name: &str, args: Map<String, Value>) -> Result<CallToolResult, String> {
        let params = CallToolRequestParams::new(name.to_string()).with_arguments(args);
        self.rt
            .block_on(async { tokio::time::timeout(Duration::from_secs(120), self.client.call_tool(params)).await })
            .map_err(|_| format!("{name} : pas de réponse de Studio"))?
            .map_err(|e| format!("{name} : {e}"))
    }

    /// Construit les arguments d'après le schéma de l'outil : `wanted` donne, pour chaque valeur,
    /// les noms de paramètre possibles ; studio_id et datamodel_type sont remplis tout seuls.
    fn args_for(&self, tool: &Tool, wanted: &[(&[&str], &str)]) -> Map<String, Value> {
        self.args_in(tool, wanted, "Edit")
    }

    /// Comme args_for, en visant `datamodel` (Edit, Server ou Client).
    fn args_in(&self, tool: &Tool, wanted: &[(&[&str], &str)], datamodel: &str) -> Map<String, Value> {
        let props = tool.input_schema.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut args = Map::new();
        for (name, schema) in &props {
            let value = if name == "studio_id" {
                self.studio_id.clone()
            } else if name == "datamodel_type" {
                Some(pick(schema, datamodel))
            } else {
                wanted.iter().find(|(aliases, _)| aliases.contains(&name.as_str())).map(|(_, v)| pick(schema, v))
            };
            if let Some(v) = value {
                args.insert(name.clone(), v);
            }
        }
        args
    }

    pub fn run_luau(&self, code: &str) -> Result<String, String> {
        let tool = self.find(&["execute_luau", "run_code"]).ok_or("le serveur MCP n'a pas d'outil pour lancer du Luau")?;
        let args = self.args_for(tool, &[(&["code", "luau", "source", "script", "command"], code)]);
        self.call(&tool.name.clone(), args)
    }

    /// Insère un objet du Creator Store : outil insert_asset du serveur intégré, sinon en Luau.
    pub fn insert_asset(&self, id: u64) -> Result<String, String> {
        let Some(tool) = self.find(&["insert_asset"]) else {
            return self.run_luau(&INSERT_LUAU.replace("__ID__", &id.to_string()));
        };
        let mut args = self.args_for(tool, &[]);
        let props = tool.input_schema.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
        if let Some((name, schema)) = props.iter().find(|(n, _)| ["asset_id", "assetId", "id"].contains(&n.as_str())) {
            let as_text = schema.get("type").and_then(Value::as_str) == Some("string");
            args.insert(name.clone(), if as_text { json!(id.to_string()) } else { json!(id) });
        }
        self.call(&tool.name.clone(), args)
    }

    pub fn can_playtest(&self) -> bool {
        self.find(&["start_stop_play"]).is_some() && self.find(&["get_console_output"]).is_some()
    }

    /// Lance le jeu, exécute `play` côté serveur pendant la partie (le personnage joue),
    /// attend `secs` secondes, capture l'écran puis arrête. Renvoie les erreurs de la console.
    pub fn playtest(&self, secs: u64, play: &str) -> Result<Playtest, String> {
        let start = self.find(&["start_stop_play"]).ok_or("pas d'outil de test")?.clone();
        let console = self.find(&["get_console_output"]).ok_or("pas d'outil console")?.clone();
        // Serveur intégré : is_start (booléen) ; ancien serveur : mode = start_play / stop.
        let mode = |v: &str| {
            let mut args = self.args_for(&start, &[(&["mode", "action", "state", "play_mode"], v)]);
            if let Some(props) = start.input_schema.get("properties").and_then(Value::as_object) {
                for (name, schema) in props {
                    if schema.get("type").and_then(Value::as_str) == Some("boolean") {
                        args.insert(name.clone(), json!(v != "stop"));
                    }
                }
            }
            args
        };
        let read = || self.call(&console.name, self.args_for(&console, &[]));
        let before = read().unwrap_or_default();
        self.call(&start.name, mode("start_play"))?;
        std::thread::sleep(Duration::from_secs(secs));
        let mut report = Playtest::default();
        if !play.is_empty() {
            if let Some(tool) = self.find(&["execute_luau", "run_code"]).cloned() {
                let args = self.args_in(&tool, &[(&["code", "luau", "source", "script", "command"], play)], "Server");
                report.play = self.call(&tool.name, args).unwrap_or_else(|e| format!("PROBLEME: le test côté serveur a échoué : {e}"));
            }
        }
        report.capture = self.capture();
        let after = read();
        let _ = self.call(&start.name, mode("stop"));
        let after = after?;
        report.errors = console_errors(after.strip_prefix(before.as_str()).unwrap_or(&after));
        Ok(report)
    }

    /// Capture de la vue de Studio (outil screen_capture), en octets d'image.
    pub fn capture(&self) -> Option<Vec<u8>> {
        use base64::Engine;
        let tool = self.find(&["screen_capture"])?;
        let r = self.call_raw(&tool.name.clone(), self.args_for(tool, &[])).ok()?;
        let img = r.content.iter().find_map(|c| c.as_image())?;
        base64::engine::general_purpose::STANDARD.decode(&img.data).ok()
    }
}

/// Ce qu'un test du jeu a vu.
#[derive(Default, Debug)]
pub struct Playtest {
    /// Lignes d'erreur de la console.
    pub errors: Vec<String>,
    /// Ce que le script de jeu a renvoyé (lignes PROBLEME: / INFO:).
    pub play: String,
    pub capture: Option<Vec<u8>>,
}

/// Insère un objet devant la caméra et le sélectionne (si Studio n'a pas l'outil insert_asset).
const INSERT_LUAU: &str = r#"local objects = game:GetObjects("rbxassetid://__ID__")
local camera = workspace.CurrentCamera
local spot = if camera then camera.CFrame.Position + camera.CFrame.LookVector * 30 else Vector3.new(0, 5, 0)
local names = {}
for _, obj in objects do
	obj.Parent = workspace
	if obj:IsA("PVInstance") then
		obj:PivotTo(CFrame.new(spot))
	end
	table.insert(names, obj.Name)
end
game:GetService("Selection"):Set(objects)
return "inséré : " .. table.concat(names, ", ")"#;

/// Où en est la place ouverte : nom, IDs, nombre de pièces, scripts et interfaces (JSON).
pub const PLACE_LUAU: &str = r#"local function count(root, class)
	local n = 0
	for _, d in root:GetDescendants() do
		if d:IsA(class) then
			n += 1
		end
	end
	return n
end
local scripts = 0
for _, name in { "Workspace", "ServerScriptService", "StarterGui", "StarterPlayer", "ReplicatedStorage", "ServerStorage" } do
	scripts += count(game:GetService(name), "LuaSourceContainer")
end
return game:GetService("HttpService"):JSONEncode({
	place = game.Name,
	placeId = game.PlaceId,
	gameId = game.GameId,
	parts = count(workspace, "BasePart"),
	scripts = scripts,
	guis = count(game:GetService("StarterGui"), "ScreenGui"),
})"#;

/// Valeur d'un paramètre : si le schéma impose une liste (enum), prend l'entrée qui ressemble à `v`.
fn pick(schema: &Value, v: &str) -> Value {
    let key = v.split('_').next().unwrap_or(v).to_lowercase();
    match schema.get("enum").and_then(Value::as_array) {
        Some(list) => list
            .iter()
            .find(|e| e.as_str().is_some_and(|s| s.to_lowercase().contains(&key)))
            .cloned()
            .unwrap_or_else(|| json!(v)),
        None => json!(v),
    }
}

/// Premier identifiant de Studio dans la réponse de list_roblox_studios.
fn find_id(v: &Value) -> Option<Value> {
    match v {
        Value::Object(m) => ["studio_id", "studioId", "id"]
            .iter()
            .find_map(|k| m.get(*k).filter(|x| x.is_string() || x.is_number()).cloned())
            .or_else(|| m.values().find_map(find_id)),
        Value::Array(a) => a.iter().find_map(find_id),
        _ => None,
    }
}

/// Lignes de console qui signalent une erreur de script.
pub fn console_errors(console: &str) -> Vec<String> {
    console
        .lines()
        .filter(|l| {
            let l = l.to_lowercase();
            l.contains("error") || l.contains("erreur") || l.contains("attempt to") || l.contains("is not a valid member") || l.contains("stack begin")
        })
        .take(10)
        .map(|l| l.trim().to_string())
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Faux serveur MCP de Studio (script Python dans tests/) : outils du serveur intégré.
    pub fn fake() -> Mcp {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_studio_mcp.py");
        Mcp::connect("python", &["-I".into(), script.into()]).expect("faux serveur MCP")
    }

    #[test]
    fn helpers() {
        assert_eq!(pick(&json!({"enum": ["Edit", "Client", "Server"]}), "Edit"), json!("Edit"));
        assert_eq!(pick(&json!({"enum": ["start_play", "stop", "run_server"]}), "stop"), json!("stop"));
        assert_eq!(pick(&json!({"type": "string"}), "Edit"), json!("Edit"));
        assert_eq!(find_id(&json!({"studios": [{"name": "A", "studio_id": "abc"}]})), Some(json!("abc")));
        for code in [INSERT_LUAU, PLACE_LUAU] {
            assert_eq!(crate::ai::check_syntax(code), Ok(()));
        }
        let errs = console_errors("Bonjour\nWorkspace.Coin.Script:3: attempt to index nil with 'Parent'\nok");
        assert_eq!(errs.len(), 1);
    }

    #[test]
    fn talks_to_fake_studio() {
        let m = fake();
        assert_eq!(m.studio_id, Some(json!("studio-1")));
        assert_eq!(m.run_luau("return 'ok'").unwrap(), "exécuté en Edit sur studio-1 : return 'ok'");
        assert!(m.can_playtest());
        let t = m.playtest(0, "return 'INFO: joué'").unwrap();
        assert_eq!(t.errors.len(), 1, "{t:?}");
        assert!(t.play.contains("Server"), "{}", t.play);
        assert_eq!(t.capture.as_deref(), Some(&b"PNG"[..]));
        assert!(m.run_luau("CRASH").is_err());
        assert_eq!(m.insert_asset(42).unwrap(), "modèle 42 inséré");
    }

    /// Studio qui répond n'importe quoi ou s'arrête en plein appel : une erreur ou un texte vide, jamais de plantage.
    #[test]
    fn weird_studio_answers() {
        let m = fake();
        assert_eq!(m.run_luau("return 'VIDE'").unwrap(), "");
        assert_eq!(m.run_luau("return 'IMAGE'").unwrap(), "");
        let _ = m.run_luau("return 'CASSE'");
        assert!(m.run_luau("return 'QUITTE'").is_err());
        assert!(m.run_luau("return 'ok'").is_err(), "Studio fermé : erreur, pas d'attente infinie");
        assert!(console_errors("").is_empty());
        assert_eq!(console_errors(&"Error x\n".repeat(50)).len(), 10);
    }
}
