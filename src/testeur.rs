//! Agent Testeur : lance le jeu dans Studio (serveur MCP officiel), fait jouer le personnage,
//! lit la console, capture l'écran, puis renvoie chaque bug à l'agent qui a écrit le code fautif.
//! 3 corrections au plus. Idées reprises de BloxForge (MIT) : partie courte avec relevé d'état
//! et vérifications nommées (run_playtest_episode, run_gameplay_assertions).

use crate::ai::{self, AiConfig, AGENTS};
use crate::mcp::Mcp;
use crate::projects::Work;
use crate::Msg;
use std::sync::mpsc::Sender;

/// Tours de correction après le premier test.
const MAX_FIXES: usize = 3;
/// Secondes de jeu avant que le personnage se mette à bouger (scripts qui démarrent).
const WARMUP_SECS: u64 = 3;

/// Joué côté serveur pendant la partie : le personnage visite quelques pièces de la map et saute.
/// Renvoie des lignes « PROBLEME: … » (bugs à corriger) et « INFO: … » (relevé d'état).
pub const PLAY_LUAU: &str = r#"local Players = game:GetService("Players")
local out = {}
local player = Players:GetPlayers()[1] or Players.PlayerAdded:Wait()
local char = player.Character or player.CharacterAdded:Wait()
local hum = char:WaitForChild("Humanoid", 5)
local root = char:WaitForChild("HumanoidRootPart", 5)
if not hum or not root then
	return "PROBLEME: le personnage n'apparaît pas (pas de Humanoid ou de HumanoidRootPart)"
end
task.wait(1)
if root.Position.Y < workspace.FallenPartsDestroyHeight + 50 or hum.Health <= 0 then
	table.insert(out, "PROBLEME: le personnage tombe dans le vide dès l'apparition : il manque un sol sous le SpawnLocation de Map_IA")
end
local map = workspace:FindFirstChild("Map_IA") or workspace
local targets = {}
for _, d in map:GetDescendants() do
	if #targets >= 4 then break end
	if d:IsA("BasePart") and d.CanCollide and d.Size.Magnitude < 60 and d ~= root then
		table.insert(targets, d)
	end
end
local died = false
hum.Died:Connect(function() died = true end)
for _, t in targets do
	if died then break end
	hum:MoveTo(t.Position + Vector3.new(0, t.Size.Y / 2 + 3, 0))
	hum.Jump = true
	local reached = hum.MoveToFinished:Wait()
	table.insert(out, "INFO: va vers " .. t:GetFullName() .. (reached and " (atteint)" or " (pas atteint)"))
end
table.insert(out, "INFO: vie " .. math.floor(hum.Health) .. "/" .. math.floor(hum.MaxHealth) .. (died and ", mort pendant le test" or ""))
local stats = player:FindFirstChild("leaderstats")
if stats then
	for _, v in stats:GetChildren() do
		if v:IsA("ValueBase") then table.insert(out, "INFO: leaderstats " .. v.Name .. " = " .. tostring(v.Value)) end
	end
end
local gui = player:FindFirstChild("PlayerGui")
if game:GetService("StarterGui"):FindFirstChild("UI_IA") and gui and not gui:FindFirstChild("UI_IA") then
	table.insert(out, "PROBLEME: l'interface UI_IA n'apparaît pas chez le joueur (ResetOnSpawn ou Parent ?)")
end
return table.concat(out, "\n")"#;

/// Teste le jeu, fait corriger les agents, et renvoie son propre travail pour la mémoire du jeu.
pub fn run(cfg: &AiConfig, request: &str, works: &mut [Work], mcp: &Mcp, tx: &Sender<Msg>) -> Work {
    let log = |ok: bool, s: String| {
        let _ = tx.send(Msg::Log(ok, s));
    };
    let mut me = Work { agent: "Testeur".into(), task: "Jouer au jeu et renvoyer les bugs".into(), ..Default::default() };
    for round in 0..=MAX_FIXES {
        log(true, format!("Testeur : lance le jeu (test {})", round + 1));
        let t = match mcp.playtest(WARMUP_SECS, PLAY_LUAU) {
            Ok(t) => t,
            Err(e) => {
                log(false, format!("Testeur : test impossible : {e}"));
                me.summary = format!("Test impossible : {e}");
                break;
            }
        };
        let capture = t.capture.as_deref().and_then(save_capture);
        let problems = problems(&t);
        let infos: Vec<&str> = t.play.lines().filter_map(|l| l.strip_prefix("INFO:")).map(str::trim).collect();
        if !infos.is_empty() {
            log(true, format!("Testeur : {}", infos.join(" ; ")));
        }
        if let Some(p) = &capture {
            log(true, format!("Testeur : capture enregistrée dans {p}"));
        }
        me.code = t.play.clone();
        if problems.is_empty() {
            log(true, "Testeur : aucun bug trouvé".into());
            me.summary = format!("Jeu testé sans erreur{}", capture.map(|p| format!(" (capture : {p})")).unwrap_or_default());
            me.applied = true;
            let _ = tx.send(Msg::StepDone(3)); // projects::STEPS[3] = « Tests »
            break;
        }
        log(false, format!("Testeur : {}", problems.join(" | ")));
        me.summary = format!("Bugs restants : {}", problems.join(" | "));
        if round == MAX_FIXES {
            log(false, format!("Testeur : {MAX_FIXES} corrections sans succès, à regarder à la main"));
            break;
        }
        // Chaque bug va à l'agent qui a écrit le code fautif.
        let mut by_agent: Vec<(usize, Vec<String>)> = vec![];
        for p in problems {
            let i = owner(&p, works);
            match by_agent.iter_mut().find(|(a, _)| *a == i) {
                Some((_, list)) => list.push(p),
                None => by_agent.push((i, vec![p])),
            }
        }
        for (i, bugs) in by_agent {
            fix(cfg, request, &mut works[i], &bugs, mcp, tx);
        }
    }
    me.date = crate::projects::now();
    me
}

/// Bugs vus pendant la partie : erreurs de la console et lignes PROBLEME du script de jeu.
fn problems(t: &crate::mcp::Playtest) -> Vec<String> {
    let mut list = t.errors.clone();
    list.extend(t.play.lines().filter_map(|l| l.strip_prefix("PROBLEME:")).map(|l| l.trim().to_string()));
    list
}

/// Quel travail a causé ce bug : celui dont le code nomme un objet cité dans l'erreur
/// (ex. « ServerScriptService.Score_IA:12 » → l'agent qui a créé Score_IA). Sinon l'agent Scripts.
pub fn owner(problem: &str, works: &[Work]) -> usize {
    let words: Vec<&str> = problem.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| w.len() >= 3).collect();
    // Les noms en _IA d'abord : ce sont ceux que les agents créent.
    let mut sorted: Vec<&&str> = words.iter().filter(|w| w.ends_with("_IA")).collect();
    sorted.extend(words.iter().filter(|w| !w.ends_with("_IA")));
    for w in sorted {
        let quoted = format!("\"{w}\"");
        if let Some(i) = works.iter().position(|x| x.applied && x.code.contains(&quoted)) {
            return i;
        }
    }
    works.iter().position(|w| w.agent == "Scripts").or_else(|| works.iter().rposition(|w| w.applied)).unwrap_or(0)
}

/// Renvoie les bugs à l'agent : il réécrit son code, qui est relancé dans Studio.
fn fix(cfg: &AiConfig, request: &str, work: &mut Work, bugs: &[String], mcp: &Mcp, tx: &Sender<Msg>) {
    let Some((i, agent)) = AGENTS.iter().enumerate().find(|(_, a)| a.name == work.agent) else { return };
    let slot = i + 1;
    let _ = tx.send(Msg::Agent(slot, "Corrige un bug du test…".into()));
    let messages = [
        ai::msg("system", &ai::system_prompt(agent, request, &work.task)),
        ai::msg("user", &format!("Jeu demandé : {request}\nTa tâche : {}", work.task)),
        ai::msg("assistant", &format!("```lua\n{}\n```", work.code)),
        ai::msg(
            "user",
            &format!("Le testeur a joué au jeu et a trouvé ces bugs : {}\nCorrige et renvoie le code complet.", bugs.join(" | ")),
        ),
    ];
    let result = ai::chat(cfg, &messages).map(|t| ai::extract_code(&t)).and_then(|code| {
        ai::check_syntax(&code).map_err(|e| format!("erreur de syntaxe : {e}"))?;
        let lint = ai::lint(&code);
        if !lint.is_empty() {
            return Err(format!("selene : {}", lint.join(" ; ")));
        }
        let _ = tx.send(Msg::Code(slot, code.clone()));
        mcp.run_luau(&code).map(|out| (code, out))
    });
    match result {
        Ok((code, out)) => {
            let _ = tx.send(Msg::Agent(slot, "Terminé".into()));
            let _ = tx.send(Msg::Log(true, format!("{} : bug corrigé : {out}", agent.name)));
            (work.code, work.summary) = (code, out);
        }
        Err(e) => {
            let _ = tx.send(Msg::Agent(slot, "Échec".into()));
            let _ = tx.send(Msg::Log(false, format!("{} : correction ratée : {e}", agent.name)));
        }
    }
}

/// Enregistre la capture dans %APPDATA%\RobloxIA\tests\capture.png et renvoie son chemin.
fn save_capture(bytes: &[u8]) -> Option<String> {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join("RobloxIA").join("tests");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("capture.png");
    std::fs::write(&path, bytes).ok()?;
    Some(path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(agent: &str, code: &str) -> Work {
        Work { agent: agent.into(), code: code.into(), applied: true, ..Default::default() }
    }

    #[test]
    fn bug_goes_to_its_author() {
        let works = [
            work("Map", r#"local f = Instance.new("Folder") f.Name = "Map_IA""#),
            work("Interface", r#"g.Name = "UI_IA""#),
            work("Scripts", r#"s.Name = "Score_IA""#),
        ];
        assert_eq!(owner("ServerScriptService.Score_IA:12: attempt to index nil", &works), 2);
        assert_eq!(owner("le personnage tombe : il manque un sol sous le SpawnLocation de Map_IA", &works), 0);
        assert_eq!(owner("l'interface UI_IA n'apparaît pas", &works), 1);
        assert_eq!(owner("erreur inconnue", &works), 2, "par défaut : Scripts");
    }

    #[test]
    fn play_script_is_valid_luau() {
        ai::check_syntax(PLAY_LUAU).unwrap();
        assert!(ai::lint(PLAY_LUAU).is_empty(), "{:?}", ai::lint(PLAY_LUAU));
    }
}
