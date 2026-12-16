//! Agent Événements : prépare une mise à jour saisonnière (Noël, Halloween…) pour faire revenir les joueurs.
//! L'IA crée le décor et une petite activité dans un dossier ; on range ce dossier dans ServerStorage et un
//! script (écrit ici, pas par l'IA) le copie dans Workspace seulement pendant les dates de l'événement.

use crate::ai::{self, AiConfig};
use crate::bridge::Bridge;
use crate::mcp::Mcp;
use crate::projects::Work;
use crate::Msg;
use serde_json::{json, Value};
use std::sync::mpsc::Sender;

pub struct Event {
    pub name: &'static str,
    /// Nom sans accent pour les objets Roblox : Evenement_<tag>_IA.
    pub tag: &'static str,
    /// (mois, jour) de début et de fin, fin comprise. Pâques est calculé à part.
    start: (u32, u32),
    end: (u32, u32),
    pub idea: &'static str,
}

pub const EVENTS: [Event; 6] = [
    Event { name: "Nouvel An", tag: "NouvelAn", start: (12, 28), end: (1, 3), idea: "feux d'artifice, confettis, compte à rebours, ballons dorés" },
    Event { name: "Saint-Valentin", tag: "SaintValentin", start: (2, 7), end: (2, 15), idea: "cœurs roses et rouges, roses, lumières douces" },
    Event { name: "Pâques", tag: "Paques", start: (0, 0), end: (0, 0), idea: "chasse aux œufs colorés cachés dans la map, fleurs, lapins" },
    Event { name: "Été", tag: "Ete", start: (6, 21), end: (8, 31), idea: "plage, parasols, bouées, soleil fort, glaces" },
    Event { name: "Halloween", tag: "Halloween", start: (10, 17), end: (11, 2), idea: "citrouilles lumineuses, brouillard, toiles d'araignée, bonbons à ramasser" },
    Event { name: "Noël", tag: "Noel", start: (12, 1), end: (12, 27), idea: "sapins décorés, neige, guirlandes lumineuses, cadeaux à ramasser" },
];

/// Jours depuis le 1970-01-01 (algorithme civil de H. Hinnant).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// (année, mois, jour) d'un nombre de jours depuis 1970.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Dimanche de Pâques (calcul grégorien anonyme, dit de Meeus).
fn easter(y: i64) -> i64 {
    let (a, b, c) = (y % 19, y / 100, y % 100);
    let (d, e) = (b / 4, b % 4);
    let g = (8 * b + 13) / 25;
    let h = (19 * a + b - d - g + 15) % 30;
    let (i, k) = (c / 4, c % 4);
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    days_from_civil(y, month as u32, day as u32)
}

impl Event {
    /// Premier et dernier jour de l'événement qui commence l'année `y`.
    fn window(&self, y: i64) -> (i64, i64) {
        if self.tag == "Paques" {
            let e = easter(y);
            return (e - 10, e + 7);
        }
        let start = days_from_civil(y, self.start.0, self.start.1);
        let end_year = if self.end < self.start { y + 1 } else { y };
        (start, days_from_civil(end_year, self.end.0, self.end.1))
    }

    /// Prochaine fenêtre pas encore finie à partir du jour `today`.
    pub fn next(&self, today: i64) -> (i64, i64) {
        let y = civil_from_days(today).0;
        (y - 1..=y + 1).map(|y| self.window(y)).find(|w| w.1 >= today).unwrap_or_else(|| self.window(y + 1))
    }
}

pub fn today() -> i64 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (secs / 86400) as i64
}

/// Événements dans l'ordre où ils arrivent (celui en cours d'abord).
pub fn upcoming(today: i64) -> Vec<(usize, i64, i64)> {
    let mut list: Vec<_> = EVENTS.iter().enumerate().map(|(i, e)| {
        let (s, f) = e.next(today);
        (i, s, f)
    }).collect();
    list.sort_by_key(|&(_, s, _)| s);
    list
}

pub fn fmt_day(days: i64) -> String {
    let (_, m, d) = civil_from_days(days);
    format!("{d:02}/{m:02}")
}

pub fn folder(ev: &Event) -> String {
    format!("Evenement_{}_IA", ev.tag)
}

/// Range le dossier de l'IA dans ServerStorage et pose le script qui l'allume pendant les dates (UTC).
/// L'attribut « Forcer » du script permet de tester l'événement hors dates.
pub fn install_luau(ev: &Event, start_day: i64, end_day: i64) -> String {
    let name = folder(ev);
    let (start, end) = (start_day * 86400, (end_day + 1) * 86400);
    let toggle = format!(
        r#"-- Agent Événements : allume « {title} » du {from} au {to} (UTC). Coche l'attribut Forcer pour tester.
local NOM, DEBUT, FIN = "{name}", {start}, {end}
local Workspace, ServerStorage = game:GetService("Workspace"), game:GetService("ServerStorage")
while true do
	local source = ServerStorage:FindFirstChild(NOM)
	local copie = Workspace:FindFirstChild(NOM)
	local actif = script:GetAttribute("Forcer") == true or (os.time() >= DEBUT and os.time() < FIN)
	if actif and source and not copie then
		source:Clone().Parent = Workspace
	elseif not actif and copie then
		copie:Destroy()
	end
	task.wait(30)
end
"#,
        title = ev.name,
        from = fmt_day(start_day),
        to = fmt_day(end_day),
    );
    format!(
        r#"local NOM = "{name}"
local Workspace, ServerStorage, SSS = game:GetService("Workspace"), game:GetService("ServerStorage"), game:GetService("ServerScriptService")
local f = Workspace:FindFirstChild(NOM)
if not f then error("Le dossier " .. NOM .. " n'existe pas dans Workspace : crée tout dedans.") end
local old = ServerStorage:FindFirstChild(NOM)
if old then old:Destroy() end
f.Parent = ServerStorage
local s = SSS:FindFirstChild(NOM) or Instance.new("Script")
s.Name = NOM
s:SetAttribute("Forcer", s:GetAttribute("Forcer") == true)
s.Source = [==[{toggle}]==]
s.Parent = SSS
return "rangé dans ServerStorage, allumé du {from} au {to} par ServerScriptService." .. NOM"#,
        from = fmt_day(start_day),
        to = fmt_day(end_day),
    )
}

fn prompt(ev: &Event) -> String {
    format!(
        "Tu es l'agent ÉVÉNEMENTS d'un jeu Roblox. Tu prépares la mise à jour saisonnière « {} » pour faire revenir \
         les joueurs : un décor du thème et une petite activité limitée dans le temps (par exemple des objets à \
         ramasser qui ajoutent des points dans leaderstats s'il existe, sinon un compteur à part). \
         Mets TOUT dans un Folder « {} » dans Workspace (remplace-le s'il existe) : pièces ancrées, lumières, \
         particules, et les Script de l'activité DANS ce dossier, jamais ailleurs, car le dossier entier sera \
         allumé et éteint selon les dates. Place le décor autour de la map existante sans la casser.\n{}",
        ev.name,
        folder(ev),
        ai::RULES
    )
}

fn run(code: &str, bridge: &Bridge, mcp: &Option<Mcp>) -> Result<String, String> {
    match mcp {
        Some(m) => m.run_luau(code),
        None => match bridge.send_and_wait("run_code", json!({ "code": code }), 60) {
            Some(r) if r.ok => Ok(r.message),
            Some(r) => Err(r.message),
            None => Err("Studio n'a pas répondu (plugin installé et place ouverte ?)".into()),
        },
    }
}

fn msg(role: &str, content: &str) -> Value {
    json!({ "role": role, "content": content })
}

const MAX_TRIES: usize = 3;

/// L'agent prépare l'événement `i` dans Studio. `context` = ce qu'on sait du jeu (plan, décisions).
pub fn prepare(cfg: AiConfig, i: usize, extra: String, context: String, bridge: Bridge, mcp: Option<Mcp>, tx: Sender<Msg>) -> Work {
    let ev = &EVENTS[i];
    let (start, end) = ev.next(today());
    let log = |ok: bool, s: String| {
        let _ = tx.send(Msg::Log(ok, s));
    };
    let task = format!("{} du {} au {} : {}{}", ev.name, fmt_day(start), fmt_day(end), ev.idea, if extra.trim().is_empty() { String::new() } else { format!(". En plus : {}", extra.trim()) });
    let mut work = Work { agent: "Événements".into(), task: task.clone(), ..Default::default() };
    log(true, format!("Événements : {task}"));
    let doc = crate::docs::for_agent(&task, &["Folder", "Part", "Script", "PointLight", "ParticleEmitter", "BillboardGui"]);
    let mut messages = vec![msg("system", &format!("{}\n\n{doc}", prompt(ev))), msg("user", &format!("{context}\nÉvénement à préparer : {task}"))];

    for attempt in 1..=MAX_TRIES {
        let code = match ai::chat(&cfg, &messages) {
            Ok(t) => ai::extract_code(&t),
            Err(e) => {
                work.summary = e;
                break;
            }
        };
        work.code = code.clone();
        let lint = ai::lint(&code);
        let problem = if let Err(e) = ai::check_syntax(&code) {
            format!("Ce code a une erreur de syntaxe Luau : {e}")
        } else if !lint.is_empty() {
            format!("L'analyse selene a trouvé ces erreurs : {}", lint.join(" ; "))
        } else {
            match run(&code, &bridge, &mcp).and_then(|out| run(&install_luau(ev, start, end), &bridge, &mcp).map(|r| format!("{out} ; {r}"))) {
                Ok(out) => {
                    (work.summary, work.applied) = (out, true);
                    break;
                }
                Err(e) if e.contains("n'a pas répondu") => {
                    work.summary = e;
                    break;
                }
                Err(e) => format!("Studio a renvoyé cette erreur : {e}"),
            }
        };
        log(false, format!("Événements (essai {attempt}) : {problem}"));
        work.summary = problem.clone();
        messages.push(msg("assistant", &format!("```lua\n{code}\n```")));
        messages.push(msg("user", &format!("{problem}\nCorrige et renvoie le code complet.")));
    }
    work.date = crate::projects::now();
    work
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 16)), (2026, 12, 16));
        assert_eq!(civil_from_days(easter(2027)), (2027, 3, 28));
        assert_eq!(civil_from_days(easter(2026)), (2026, 4, 5));
    }

    #[test]
    fn next_window() {
        let today = days_from_civil(2026, 12, 16);
        // Noël est en cours, Nouvel An arrive et finit l'année suivante.
        assert_eq!(upcoming(today)[0].0, 5);
        let (s, e) = EVENTS[0].next(today);
        assert_eq!((civil_from_days(s), civil_from_days(e)), ((2026, 12, 28), (2027, 1, 3)));
        // Le 2 janvier, le Nouvel An commencé l'année d'avant est encore en cours.
        let (s, _) = EVENTS[0].next(days_from_civil(2027, 1, 2));
        assert_eq!(civil_from_days(s), (2026, 12, 28));
        // Halloween déjà passé : celui de l'an prochain.
        assert_eq!(civil_from_days(EVENTS[4].next(today).0), (2027, 10, 17));
    }

    /// Fausse IA (1re réponse plante dans Studio, 2e bonne) + faux Studio MCP : l'agent corrige puis range.
    #[test]
    fn prepare_with_fake_ai_and_fake_studio() {
        let server = tiny_http::Server::http("127.0.0.1:34993").unwrap();
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let code = if body.contains("Corrige") { "print(1)" } else { "CRASH()" };
                let answer = format!("```lua\n{code}\nreturn \"décor posé\"\n```");
                let resp = json!({"choices": [{"message": {"content": answer}}]}).to_string();
                let _ = req.respond(tiny_http::Response::from_string(resp));
            }
        });
        let cfg = AiConfig { url: "http://127.0.0.1:34993/v1/chat/completions".into(), model: "faux".into(), ..AiConfig::default() };
        let (tx, _rx) = std::sync::mpsc::channel();
        let w = prepare(cfg, 5, String::new(), String::new(), Bridge::default(), Some(crate::mcp::tests::fake()), tx);
        assert!(w.applied, "{}", w.summary);
        assert!(w.task.starts_with("Noël"), "{}", w.task);
        assert!(w.summary.contains("Evenement_Noel_IA"), "{}", w.summary);
    }

    #[test]
    fn install_script_is_valid() {
        for ev in &EVENTS {
            let (s, e) = ev.next(days_from_civil(2026, 12, 16));
            let code = install_luau(ev, s, e);
            assert!(ai::check_syntax(&code).is_ok(), "{code}");
            assert!(ai::lint(&code).is_empty(), "{:?}", ai::lint(&code));
            let inner = code.split("[==[").nth(1).unwrap().split("]==]").next().unwrap();
            assert!(ai::check_syntax(inner).is_ok());
            assert!(ai::lint(inner).is_empty(), "{:?}", ai::lint(inner));
        }
    }
}
