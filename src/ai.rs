//! Agents IA : un chef découpe la demande, puis un agent par domaine (map, interface, scripts)
//! écrit du Luau qui part directement dans Studio. En cas d'erreur, l'agent corrige une fois.
//!
//! Toute IA au format OpenAI (`/chat/completions`) marche : Pollinations (gratuit sans clé),
//! Groq ou Gemini (clé gratuite), Ollama (local).

use crate::bridge::Bridge;
use crate::mcp::Mcp;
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
    /// Classes Roblox dont on lui donne la doc.
    classes: &'static [&'static str],
    prompt: &'static str,
}

pub const AGENTS: [Agent; 3] = [
    Agent {
        name: "Map",
        key: "map",
        step: 0,
        classes: &["Part", "Model", "Folder", "SpawnLocation", "Lighting", "Terrain"],
        prompt: "Tu es l'agent MAP. Tu construis le décor et le terrain : sol, bâtiments, obstacles, \
                 décorations, points d'apparition (SpawnLocation), éclairage (Lighting). \
                 Range tout dans un Folder « Map_IA » dans Workspace (remplace-le s'il existe). \
                 Pièces ancrées (Anchored = true), couleurs et matériaux soignés.",
    },
    Agent {
        name: "Interface",
        key: "ui",
        step: 1,
        classes: &["ScreenGui", "Frame", "TextLabel", "TextButton", "UICorner", "UIStroke", "LocalScript"],
        prompt: "Tu es l'agent INTERFACE. Tu crées l'interface joueur : un ScreenGui « UI_IA » dans StarterGui \
                 (remplace-le s'il existe) avec Frame, TextLabel, TextButton, UICorner, UIStroke… \
                 Interface moderne, lisible sur PC et mobile (Scale plutôt qu'Offset). \
                 La logique côté client va dans un LocalScript dans ce ScreenGui (remplis sa propriété Source).",
    },
    Agent {
        name: "Scripts",
        key: "scripts",
        step: 2,
        classes: &["Script", "LocalScript", "RemoteEvent", "Players", "ReplicatedStorage", "ServerScriptService", "BasePart"],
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
    Reste concis : 120 lignes au plus, avec des boucles et des fonctions plutôt que des répétitions. \
    Termine par `return \"résumé court de ce qui a été créé\"`.";

/// Essais par agent (le premier + les corrections).
const MAX_TRIES: usize = 3;
/// Durée du test automatique du jeu (serveur MCP officiel seulement).
const PLAYTEST_SECS: u64 = 6;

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
            // 402/429 : limite de l'offre gratuite ; 5xx : service saturé un instant.
            Err(e) if tries < 4 && (e.starts_with("HTTP 402") || e.starts_with("HTTP 429") || e.starts_with("HTTP 5")) => {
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

/// Réponse de l'IA coupée en route (trop longue) : le code ne finit pas par son `return`.
fn looks_cut(code: &str) -> bool {
    let last = code.trim_end().lines().last().unwrap_or("").trim_start();
    // Même un `return` peut être coupé en plein milieu de sa chaîne.
    !last.starts_with("return") || check_syntax(last).is_err()
}

/// Lit le JSON du chef : une tâche (éventuellement vide) par agent, dans l'ordre de AGENTS.
pub fn parse_plan(text: &str) -> Result<Vec<String>, String> {
    let (a, b) = (text.find('{'), text.rfind('}'));
    let (Some(a), Some(b)) = (a, b) else { return Err("le chef n'a pas renvoyé de JSON".into()) };
    let v: Value = serde_json::from_str(&text[a..=b]).map_err(|e| format!("JSON du chef illisible : {e}"))?;
    Ok(AGENTS.iter().map(|ag| v[ag.key].as_str().unwrap_or("").trim().to_string()).collect())
}

/// Tout le travail des agents, dans un thread à part (l'interface reste fluide).
/// `mcp` : le serveur MCP officiel de Studio s'il est connecté, sinon le plugin maison (`bridge`).
pub fn run_pipeline(cfg: AiConfig, request: String, bridge: Bridge, mcp: Option<Mcp>, tx: Sender<Msg>) {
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
        // Extraits de la doc officielle Roblox utiles à cette tâche, pour qu'il invente moins.
        let doc = crate::docs::for_agent(&format!("{request} {task}"), agent.classes);
        let system = if doc.is_empty() { format!("{}\n{RULES}", agent.prompt) } else { format!("{}\n{RULES}\n\n{doc}", agent.prompt) };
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

            // Le problème à renvoyer à l'agent, s'il y en a un.
            let problem = if let Err(e) = check_syntax(&code) {
                // Erreur de syntaxe : on la renvoie à l'agent sans déranger Studio.
                if looks_cut(&code) {
                    "Ton code a été coupé : il était trop long. Renvoie une version BEAUCOUP plus courte (moins de 100 lignes), qui finit par return.".to_string()
                } else {
                    format!("Ce code a une erreur de syntaxe Luau : {e}")
                }
            } else {
                state(slot, "Envoie à Studio…");
                let result = match &mcp {
                    Some(m) => m.run_luau(&code),
                    None => match bridge.send_and_wait("run_code", json!({ "code": code }), 60) {
                        Some(r) if r.ok => Ok(r.message),
                        Some(r) => Err(r.message),
                        None => {
                            state(slot, "Studio absent");
                            log(false, format!("{} : Studio n'a pas répondu (plugin installé et place ouverte ?)", agent.name));
                            break;
                        }
                    },
                };
                match result {
                    Err(e) => format!("Studio a renvoyé cette erreur : {e}"),
                    Ok(out) => {
                        // Boucle de test : on lance le jeu quelques secondes et on lit la console.
                        let errors = match &mcp {
                            Some(m) if m.can_playtest() => {
                                state(slot, "Teste le jeu…");
                                m.playtest(PLAYTEST_SECS).unwrap_or_else(|e| {
                                    log(false, format!("{} : test du jeu impossible : {e}", agent.name));
                                    vec![]
                                })
                            }
                            _ => vec![],
                        };
                        if errors.is_empty() || attempt == MAX_TRIES {
                            if !errors.is_empty() {
                                log(false, format!("{} : erreurs restantes au test : {}", agent.name, errors.join(" | ")));
                            }
                            state(slot, "Terminé");
                            log(true, format!("{} : {out}", agent.name));
                            done.push(format!("{} : {out}", agent.name));
                            let _ = tx.send(Msg::StepDone(agent.step));
                            break;
                        }
                        format!("Le code s'est exécuté, mais pendant le test du jeu la console a montré : {}", errors.join(" | "))
                    }
                }
            };
            log(false, format!("{} (essai {attempt}) : {problem}", agent.name));
            if attempt == MAX_TRIES {
                state(slot, "Échec");
            }
            messages.push(msg("assistant", &format!("```lua\n{code}\n```")));
            messages.push(msg("user", &format!("{problem}\nCorrige et renvoie le code complet.")));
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
    fn cut_detection() {
        assert!(looks_cut("local a = 1\nreturn \"Plateforme d'explo"));
        assert!(!looks_cut("local a = 1\nreturn \"ok\"\n"));
    }

    #[test]
    fn retry_delay() {
        assert_eq!(retry_after("HTTP 402 : Free limit. Retry after 41s, or get"), 41);
        assert_eq!(retry_after("HTTP 429 : trop vite"), 45);
        assert_eq!(retry_after("HTTP 503 : at its limit. Retry after 10s, or"), 10);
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

    /// Récupère les messages du pipeline et les affiche.
    fn drain(rx: std::sync::mpsc::Receiver<Msg>) -> (Vec<usize>, Vec<String>) {
        let (mut steps, mut logs) = (vec![], vec![]);
        for m in rx.try_iter() {
            match m {
                Msg::Log(ok, s) => {
                    println!("{} {s}", if ok { "✓" } else { "✗" });
                    logs.push(s);
                }
                Msg::Code(i, c) => println!("----- code agent {i} ({} lignes) -----\n{c}", c.lines().count()),
                Msg::StepDone(s) => steps.push(s),
                _ => {}
            }
        }
        (steps, logs)
    }

    /// Tout le trajet, sans internet : fausse IA (serveur HTTP local) + faux Studio MCP.
    /// Le premier test du jeu montre une erreur : l'agent doit la recevoir et corriger.
    #[test]
    fn pipeline_with_fake_ai_and_fake_studio() {
        let server = tiny_http::Server::http("127.0.0.1:34992").unwrap();
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let answer = if body.contains("CHEF DE PROJET") {
                    r#"{"map": "une plateforme", "ui": "", "scripts": "un score"}"#.to_string()
                } else {
                    "```lua\nlocal p = Instance.new(\"Part\")\np.Parent = workspace\nreturn \"créé\"\n```".to_string()
                };
                let resp = json!({"choices": [{"message": {"content": answer}}]}).to_string();
                let _ = req.respond(tiny_http::Response::from_string(resp));
            }
        });
        let cfg = AiConfig { url: "http://127.0.0.1:34992/v1/chat/completions".into(), key: String::new(), model: "faux".into() };
        let (tx, rx) = std::sync::mpsc::channel();
        run_pipeline(cfg, "un obby".into(), Bridge::default(), Some(crate::mcp::tests::fake()), tx);
        let (steps, logs) = drain(rx);
        assert_eq!(steps, vec![0, 2], "map et scripts réussis, interface sans tâche");
        assert!(logs.iter().any(|l| l.contains("pendant le test du jeu") && l.contains("leaderstats")), "{logs:?}");
    }

    /// Tout le trajet avec la vraie IA gratuite, la vraie doc Roblox et le faux Studio MCP :
    /// `cargo test live_pipeline -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_pipeline() {
        let (tx, rx) = std::sync::mpsc::channel();
        let req = "Une plateforme avec 5 pièces à ramasser et un compteur de score".to_string();
        run_pipeline(AiConfig::default(), req, Bridge::default(), Some(crate::mcp::tests::fake()), tx);
        let (steps, logs) = drain(rx);
        let syntax = logs.iter().filter(|l| l.contains("syntaxe")).count();
        println!("étapes réussies : {steps:?}, erreurs de syntaxe corrigées : {syntax}");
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
