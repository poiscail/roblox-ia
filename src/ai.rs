//! Agents IA : un chef découpe la demande, puis un agent par domaine (map, interface, scripts)
//! écrit du Luau qui part directement dans Studio. En cas d'erreur, l'agent corrige une fois.
//!
//! Toute IA au format OpenAI (`/chat/completions`) marche : Pollinations (gratuit sans clé),
//! Groq ou Gemini (clé gratuite), Ollama (local).

use crate::bridge::Bridge;
use crate::Msg;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::mpsc::Sender;
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct AiConfig {
    pub url: String,
    pub key: String,
    pub model: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        PRESETS[0].config()
    }
}

pub struct Preset {
    pub name: &'static str,
    pub url: &'static str,
    pub model: &'static str,
    pub help: &'static str,
}

impl Preset {
    pub fn config(&self) -> AiConfig {
        AiConfig { url: self.url.into(), key: String::new(), model: self.model.into() }
    }
}

pub const PRESETS: [Preset; 4] = [
    Preset {
        name: "Pollinations",
        url: "https://text.pollinations.ai/openai",
        model: "openai",
        help: "Gratuit, sans clé ni compte, mais limité à 1 réponse toutes les 45 s (les agents prennent ~4 min).",
    },
    Preset {
        name: "Groq",
        url: "https://api.groq.com/openai/v1/chat/completions",
        model: "llama-3.3-70b-versatile",
        help: "Clé gratuite sur console.groq.com. Très rapide.",
    },
    Preset {
        name: "Gemini",
        url: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        model: "gemini-2.5-flash",
        help: "Clé gratuite sur aistudio.google.com.",
    },
    Preset {
        name: "Ollama",
        url: "http://localhost:11434/v1/chat/completions",
        model: "qwen2.5-coder",
        help: "100 % local et gratuit : installe Ollama puis `ollama pull qwen2.5-coder`.",
    },
];

pub struct Agent {
    pub name: &'static str,
    pub key: &'static str,
    /// Étape du projet cochée quand l'agent réussit (voir projects::STEPS).
    pub step: usize,
    prompt: &'static str,
}

pub const AGENTS: [Agent; 3] = [
    Agent {
        name: "Map",
        key: "map",
        step: 0,
        prompt: "Tu es l'agent MAP. Tu construis le décor et le terrain : sol, bâtiments, obstacles, \
                 décorations, points d'apparition (SpawnLocation), éclairage (Lighting). \
                 Range tout dans un Folder « Map_IA » dans Workspace (remplace-le s'il existe). \
                 Pièces ancrées (Anchored = true), couleurs et matériaux soignés.",
    },
    Agent {
        name: "Interface",
        key: "ui",
        step: 1,
        prompt: "Tu es l'agent INTERFACE. Tu crées l'interface joueur : un ScreenGui « UI_IA » dans StarterGui \
                 (remplace-le s'il existe) avec Frame, TextLabel, TextButton, UICorner, UIStroke… \
                 Interface moderne, lisible sur PC et mobile (Scale plutôt qu'Offset). \
                 La logique côté client va dans un LocalScript dans ce ScreenGui (remplis sa propriété Source).",
    },
    Agent {
        name: "Scripts",
        key: "scripts",
        step: 2,
        prompt: "Tu es l'agent SCRIPTS. Tu écris la logique du jeu : Script dans ServerScriptService, \
                 LocalScript dans StarterPlayer.StarterPlayerScripts, RemoteEvent dans ReplicatedStorage, \
                 leaderstats si utile. Crée chaque script avec Instance.new puis remplis sa propriété Source \
                 avec le code Luau du jeu. Nomme-les avec le suffixe « _IA » et remplace ceux qui existent déjà.",
    },
];

const RULES: &str = "Règles : réponds UNIQUEMENT avec un bloc ```lua contenant du Luau. \
    Ce code est exécuté UNE fois dans Roblox Studio, en mode édition, depuis un plugin (loadstring). \
    Il doit créer directement les objets (Instance.new, game:GetService). \
    Pas de wait ni de boucle infinie au niveau supérieur (c'est permis dans le Source des scripts créés). \
    Écris le Source des scripts entre [==[ et ]==] pour ne jamais casser les chaînes. \
    N'invente pas d'API : seulement des classes, propriétés et services Roblox réels. \
    Termine par `return \"résumé court de ce qui a été créé\"`.";

/// Essais par agent (le premier + les corrections).
const MAX_TRIES: usize = 3;

const CHEF: &str = "Tu es le CHEF DE PROJET d'un jeu Roblox. Découpe la demande en trois tâches précises, \
    une par agent : map (décor, terrain), ui (interface joueur), scripts (logique du jeu). \
    Réponds UNIQUEMENT en JSON : {\"map\": \"...\", \"ui\": \"...\", \"scripts\": \"...\"}. \
    Mets une chaîne vide pour un agent qui n'a rien à faire.";

/// Un appel à l'IA : renvoie le texte de la réponse.
/// Les offres gratuites limitent le rythme (Pollinations : 1 réponse / 45 s) : on attend et on réessaie.
pub fn chat(cfg: &AiConfig, messages: &[Value]) -> Result<String, String> {
    let mut tries = 0;
    loop {
        match chat_once(cfg, messages) {
            Err(e) if tries < 4 && (e.starts_with("HTTP 402") || e.starts_with("HTTP 429")) => {
                tries += 1;
                std::thread::sleep(Duration::from_secs(retry_after(&e) + 2));
            }
            r => return r,
        }
    }
}

/// Lit « Retry after 41s » dans le message d'erreur ; 45 s sinon.
fn retry_after(err: &str) -> u64 {
    err.split("Retry after ")
        .nth(1)
        .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(45)
        .min(90)
}

fn chat_once(cfg: &AiConfig, messages: &[Value]) -> Result<String, String> {
    let mut req = ureq::post(&cfg.url).timeout(Duration::from_secs(240));
    if !cfg.key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", cfg.key.trim()));
    }
    let resp = req.send_json(json!({ "model": cfg.model, "messages": messages })).map_err(|e| match e {
        ureq::Error::Status(code, r) => format!("HTTP {code} : {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>()),
        e => e.to_string(),
    })?;
    let v: Value = resp.into_json().map_err(|e| e.to_string())?;
    v["choices"][0]["message"]["content"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("réponse inattendue de l'IA : {}", v.to_string().chars().take(300).collect::<String>()))
}

fn msg(role: &str, content: &str) -> Value {
    json!({ "role": role, "content": content })
}

/// Garde le contenu du premier bloc ``` s'il y en a un.
pub fn extract_code(text: &str) -> String {
    let Some(start) = text.find("```") else { return text.trim().to_string() };
    let after = &text[start + 3..];
    let body = after.split_once('\n').map(|(_, b)| b).unwrap_or(after);
    body.split("```").next().unwrap_or(body).trim().to_string()
}

/// Vérifie la syntaxe Luau avant d'envoyer à Studio (sans connaître l'API Roblox).
pub fn check_syntax(code: &str) -> Result<(), String> {
    full_moon::parse(code).map(|_| ()).map_err(|errs| {
        errs.iter().take(3).map(|e| e.to_string()).collect::<Vec<_>>().join(" ; ")
    })
}

/// Lit le JSON du chef : une tâche (éventuellement vide) par agent, dans l'ordre de AGENTS.
pub fn parse_plan(text: &str) -> Result<Vec<String>, String> {
    let (a, b) = (text.find('{'), text.rfind('}'));
    let (Some(a), Some(b)) = (a, b) else { return Err("le chef n'a pas renvoyé de JSON".into()) };
    let v: Value = serde_json::from_str(&text[a..=b]).map_err(|e| format!("JSON du chef illisible : {e}"))?;
    Ok(AGENTS.iter().map(|ag| v[ag.key].as_str().unwrap_or("").trim().to_string()).collect())
}

/// Tout le travail des agents, dans un thread à part (l'interface reste fluide).
pub fn run_pipeline(cfg: AiConfig, request: String, bridge: Bridge, tx: Sender<Msg>) {
    let log = |ok: bool, s: String| {
        let _ = tx.send(Msg::Log(ok, s));
    };
    let state = |i: usize, s: &str| {
        let _ = tx.send(Msg::Agent(i, s.to_string()));
    };

    // Agent 0 = chef, puis 1.. = AGENTS.
    state(0, "Découpe la demande…");
    let plan = chat(&cfg, &[msg("system", CHEF), msg("user", &request)]).and_then(|t| parse_plan(&t));
    let tasks = match plan {
        Ok(t) => t,
        Err(e) => {
            state(0, "Échec");
            log(false, format!("Chef : {e}"));
            let _ = tx.send(Msg::PipelineEnd);
            return;
        }
    };
    state(0, "Plan prêt");
    log(true, "Chef : plan prêt".into());

    // Ce que les agents précédents ont créé, pour que les noms restent cohérents (ex. leaderstats, RemoteEvent).
    let mut done: Vec<String> = vec![];
    for (i, (agent, task)) in AGENTS.iter().zip(tasks).enumerate() {
        let slot = i + 1;
        if task.is_empty() {
            state(slot, "Rien à faire");
            continue;
        }
        log(true, format!("{} : {task}", agent.name));
        let system = format!("{}\n{RULES}", agent.prompt);
        let before = if done.is_empty() { String::new() } else { format!("\nDéjà créé par les autres agents : {}", done.join(" ; ")) };
        let mut messages = vec![msg("system", &system), msg("user", &format!("Jeu demandé : {request}\nTa tâche : {task}{before}"))];

        for attempt in 1..=MAX_TRIES {
            state(slot, if attempt == 1 { "Écrit le code…" } else { "Corrige son code…" });
            let code = match chat(&cfg, &messages) {
                Ok(t) => extract_code(&t),
                Err(e) => {
                    state(slot, "Échec");
                    log(false, format!("{} : {e}", agent.name));
                    break;
                }
            };
            let _ = tx.send(Msg::Code(slot, code.clone()));
            // Erreur de syntaxe : on la renvoie à l'agent sans déranger Studio.
            if let Err(e) = check_syntax(&code) {
                log(false, format!("{} (essai {attempt}) : syntaxe Luau invalide : {e}", agent.name));
                if attempt == MAX_TRIES {
                    state(slot, "Échec");
                }
                messages.push(msg("assistant", &format!("```lua\n{code}\n```")));
                messages.push(msg("user", &format!("Ce code a une erreur de syntaxe Luau : {e}\nCorrige et renvoie le code complet.")));
                continue;
            }
            state(slot, "Envoie à Studio…");
            match bridge.send_and_wait("run_code", json!({ "code": code }), 60) {
                Some(r) if r.ok => {
                    state(slot, "Terminé");
                    log(true, format!("{} : {}", agent.name, r.message));
                    done.push(format!("{} : {}", agent.name, r.message));
                    let _ = tx.send(Msg::StepDone(agent.step));
                    break;
                }
                Some(r) => {
                    log(false, format!("{} (essai {attempt}) : {}", agent.name, r.message));
                    if attempt == MAX_TRIES {
                        state(slot, "Échec");
                    }
                    messages.push(msg("assistant", &format!("```lua\n{code}\n```")));
                    messages.push(msg("user", &format!("Studio a renvoyé cette erreur : {}\nCorrige et renvoie le code complet.", r.message)));
                }
                None => {
                    state(slot, "Studio absent");
                    log(false, format!("{} : Studio n'a pas répondu (plugin installé et place ouverte ?)", agent.name));
                    break;
                }
            }
        }
    }
    log(true, "Agents : travail terminé".into());
    let _ = tx.send(Msg::PipelineEnd);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_extracted() {
        assert_eq!(extract_code("voilà\n```lua\nprint(1)\n```\nfin"), "print(1)");
        assert_eq!(extract_code("```\nprint(2)\n```"), "print(2)");
        assert_eq!(extract_code("print(3)"), "print(3)");
    }

    #[test]
    fn retry_delay() {
        assert_eq!(retry_after("HTTP 402 : Free limit. Retry after 41s, or get"), 41);
        assert_eq!(retry_after("HTTP 429 : trop vite"), 45);
    }

    #[test]
    fn syntax_check() {
        assert!(check_syntax("local p = Instance.new(\"Part\")\np.Parent = workspace\nreturn \"ok\"").is_ok());
        assert!(check_syntax("local x: number = 1\nx += 1").is_ok(), "syntaxe propre à Luau");
        assert!(check_syntax("local p = = 3").is_err());
        assert!(check_syntax("if true then print(1)").is_err());
    }

    #[test]
    fn plan_is_parsed() {
        let p = parse_plan("Voici : {\"map\": \"une île\", \"ui\": \"\", \"scripts\": \"des pièces\"} ok").unwrap();
        assert_eq!(p, vec!["une île", "", "des pièces"]);
        assert!(parse_plan("pas de json").is_err());
    }

    /// Tout le trajet avec la vraie IA gratuite et un faux Studio (qui joue le plugin en HTTP
    /// et accepte tout le code) : `cargo test live_pipeline -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_pipeline() {
        use crate::bridge::http_test::call;
        const PORT: u16 = 34991;
        let bridge = Bridge::default();
        bridge.start_server_on(PORT).unwrap();
        std::thread::spawn(|| loop {
            let r = call(PORT, "GET /poll?place=Faux HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
            let body = r.split("\r\n\r\n").nth(1).unwrap_or("[]");
            for c in serde_json::from_str::<Vec<Value>>(body).unwrap_or_default() {
                let res = json!({"id": c["id"], "ok": true, "message": "code exécuté (faux Studio)"}).to_string();
                call(PORT, &format!("POST /result HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{res}", res.len()));
            }
            std::thread::sleep(Duration::from_millis(300));
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let req = "Une plateforme avec 5 pièces à ramasser et un compteur de score".to_string();
        run_pipeline(AiConfig::default(), req, bridge, tx);
        let (mut steps, mut bad_syntax) = (vec![], 0);
        for m in rx.try_iter() {
            match m {
                Msg::Log(ok, s) => {
                    bad_syntax += s.contains("syntaxe") as usize;
                    println!("{} {s}", if ok { "✓" } else { "✗" });
                }
                Msg::Code(i, c) => println!("----- code agent {i} ({} lignes) -----\n{c}", c.lines().count()),
                Msg::StepDone(s) => steps.push(s),
                _ => {}
            }
        }
        println!("étapes réussies : {steps:?}, erreurs de syntaxe corrigées : {bad_syntax}");
        assert!(!steps.is_empty());
    }

    /// Le chef de projet avec la vraie IA gratuite : `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn live_chef() {
        let t = chat(&AiConfig::default(), &[msg("system", CHEF), msg("user", "Un obby simple avec 3 niveaux")]).unwrap();
        let plan = parse_plan(&t).unwrap();
        assert!(plan.iter().any(|t| !t.is_empty()), "{t}");
    }
}
