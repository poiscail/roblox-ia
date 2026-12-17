//! Essai guidé : vérifie pas à pas que la chaîne marche (serveur MCP de Studio, Luau,
//! construction, partie test). Réutilise le modèle Obby (gameplan) et le jeu du Testeur.

use crate::mcp::{self, Mcp};
use crate::Msg;
use std::sync::mpsc::Sender;

/// (étape, conseil si elle échoue).
pub const STEPS: [(&str, &str); 5] = [
    ("Serveur MCP de Studio installé", "Installe Roblox Studio, puis active l'option « Enable Studio as MCP server » (voir la doc ci-dessous)."),
    ("Studio ouvert et joignable", "Ouvre Roblox Studio avec une place (Baseplate vide conseillée), puis relance l'essai."),
    ("Lancer du Luau dans Studio", "Studio refuse le code : vérifie qu'une place est bien ouverte en mode édition."),
    ("Poser un petit obby test", "La construction a échoué : regarde le message, puis relance l'essai sur une Baseplate vide."),
    ("Jouer à l'obby (test de jeu)", "Le test a vu des erreurs : regarde la console de Studio. Le reste de la chaîne marche."),
];

/// Lance l'essai complet sur le vrai Studio. Envoie Msg::Essai(étape, résultat) ; s'arrête au premier échec.
pub fn run(tx: &Sender<Msg>) {
    let send = |i: usize, r: Result<String, String>| {
        let ok = r.is_ok();
        let _ = tx.send(Msg::Essai(i, r));
        ok
    };
    let Some(bat) = mcp::bat_path() else {
        send(0, Err("mcp.bat introuvable dans %LOCALAPPDATA%\\Roblox".into()));
        return;
    };
    send(0, Ok(bat.display().to_string()));
    match Mcp::connect_official() {
        Ok(m) => {
            send(1, Ok("connecté".into()));
            steps(&m, 2, send);
        }
        Err(e) => {
            send(1, Err(e));
        }
    }
}

/// Étapes 2 à 4, sur un Studio déjà connecté. `send` renvoie false pour arrêter.
pub fn steps(m: &Mcp, secs: u64, send: impl Fn(usize, Result<String, String>) -> bool) {
    if !send(2, m.run_luau(mcp::PLACE_LUAU).map(|t| format!("place lue : {}", t.chars().take(120).collect::<String>()))) {
        return;
    }
    let obby = crate::gameplan::template("Obby").expect("modèle Obby");
    if !send(3, m.run_luau(&obby.luau())) {
        return;
    }
    if !m.can_playtest() {
        send(4, Err("ce serveur MCP ne sait pas lancer une partie".into()));
        return;
    }
    let r = m.playtest(secs, crate::testeur::PLAY_LUAU).and_then(|t| {
        let mut bugs = t.errors.clone();
        bugs.extend(t.play.lines().filter_map(|l| l.strip_prefix("PROBLEME:")).map(|l| l.trim().to_string()));
        let capture = if t.capture.is_some() { ", capture reçue" } else { "" };
        if bugs.is_empty() {
            Ok(format!("partie jouée sans erreur{capture}"))
        } else {
            Err(bugs.join(" | "))
        }
    });
    send(4, r);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    #[test]
    fn essai_sur_faux_studio() {
        let m = crate::mcp::tests::fake();
        let seen = RefCell::new(vec![]);
        super::steps(&m, 0, |i, r| {
            let ok = r.is_ok();
            seen.borrow_mut().push((i, ok));
            ok
        });
        // Le faux Studio met une erreur de script dans la console à la 1re partie.
        assert_eq!(*seen.borrow(), vec![(2, true), (3, true), (4, false)]);
        let seen = RefCell::new(vec![]);
        super::steps(&m, 0, |i, r| {
            seen.borrow_mut().push((i, r.is_ok()));
            true
        });
        assert_eq!(seen.borrow().last(), Some(&(4, true)));
    }
}
