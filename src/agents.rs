//! Les agents IA : un chef découpe la demande, puis Map, UI et Scripts écrivent chacun leur code Luau.

use crate::ai::{self, AiConfig};

pub const AGENTS: [(&str, &str); 3] = [
    ("map", "Map : terrain, bâtiments, décor et éclairage dans Workspace et Lighting."),
    ("ui", "UI : interfaces ScreenGui dans StarterGui (menus, HUD, boutons), avec leurs LocalScripts."),
    ("scripts", "Scripts : logique du jeu côté serveur (ServerScriptService) et modules partagés (ReplicatedStorage)."),
];

#[derive(Clone, Debug)]
pub struct Proposal {
    pub agent: String,
    pub task: String,
    pub summary: String,
    pub luau: String,
}

const CHEF: &str = "Tu es le chef de projet d'un jeu Roblox. Découpe la demande de l'utilisateur en tâches \
pour ces agents :\n{agents}\nRéponds UNIQUEMENT avec un tableau JSON : \
[{\"agent\":\"map|ui|scripts\",\"task\":\"consigne précise en français\"}]. \
Au plus une tâche par agent, n'utilise que les agents utiles.";

const WORKER: &str = "Tu es l'agent {agent} d'un studio Roblox. Tu écris du code Luau exécuté UNE fois dans \
Roblox Studio en mode édition (via loadstring dans un plugin) pour construire la place : crée les Instances, \
règle leurs propriétés, et mets le code de jeu dans des Script/LocalScript/ModuleScript via leur propriété Source. \
N'utilise ni wait() ni boucles infinies au niveau supérieur, ni HttpService. Nomme clairement chaque objet. \
Réponds UNIQUEMENT avec un objet JSON : {\"summary\":\"ce que tu fais, en une ou deux phrases\",\"luau\":\"le code\"}.";

/// Demande au chef le découpage, puis fait travailler les agents en parallèle.
pub fn run(cfg: &AiConfig, request: &str, place: &str) -> Result<Vec<Result<Proposal, String>>, String> {
    let roles = AGENTS.iter().map(|(_, d)| format!("- {d}")).collect::<Vec<_>>().join("\n");
    let user = format!("État actuel de la place : {place}\n\nDemande : {request}");
    let answer = ai::chat(cfg, &CHEF.replace("{agents}", &roles), &user)?;
    let tasks = parse_plan(&answer).ok_or_else(|| format!("Le chef n'a pas renvoyé de plan lisible :\n{answer}"))?;
    if tasks.is_empty() {
        return Err("Le chef n'a confié aucune tâche.".into());
    }
    // Un thread par agent : les appels IA sont lents, autant les lancer en même temps.
    Ok(std::thread::scope(|s| {
        let handles: Vec<_> = tasks
            .into_iter()
            .map(|(agent, task)| s.spawn(move || work(cfg, &agent, &task, place)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("agent planté".into()))).collect()
    }))
}

fn work(cfg: &AiConfig, agent: &str, task: &str, place: &str) -> Result<Proposal, String> {
    let role = AGENTS.iter().find(|(k, _)| *k == agent).map(|(_, d)| *d).unwrap_or(agent);
    let answer = ai::chat(cfg, &WORKER.replace("{agent}", role), &format!("État de la place : {place}\n\nTâche : {task}"))
        .map_err(|e| format!("{agent} : {e}"))?;
    parse_work(agent, task, &answer).ok_or_else(|| format!("{agent} : réponse illisible\n{answer}"))
}

fn parse_plan(answer: &str) -> Option<Vec<(String, String)>> {
    let v = ai::extract_json(answer)?;
    Some(
        v.as_array()?
            .iter()
            .filter_map(|t| {
                let agent = t["agent"].as_str()?.to_lowercase();
                AGENTS.iter().any(|(k, _)| *k == agent).then(|| (agent, t["task"].as_str().unwrap_or("").to_string()))
            })
            .collect(),
    )
}

fn parse_work(agent: &str, task: &str, answer: &str) -> Option<Proposal> {
    let v = ai::extract_json(answer)?;
    Some(Proposal {
        agent: agent.into(),
        task: task.into(),
        summary: v["summary"].as_str().unwrap_or("").into(),
        luau: v["luau"].as_str()?.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_et_travail() {
        let plan = parse_plan("```json\n[{\"agent\":\"Map\",\"task\":\"une île\"},{\"agent\":\"son\",\"task\":\"x\"}]\n```").unwrap();
        assert_eq!(plan, vec![("map".to_string(), "une île".to_string())]);
        let p = parse_work("ui", "menu", "{\"summary\":\"Un menu\",\"luau\":\"print(1)\"}").unwrap();
        assert_eq!((p.summary.as_str(), p.luau.as_str()), ("Un menu", "print(1)"));
        assert!(parse_work("ui", "menu", "{\"summary\":\"rien\"}").is_none());
    }
}
