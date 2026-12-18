//! Quota des IA gratuites : ce qu'il reste sur chaque service, pour la jauge des Réglages
//! et pour que la bascule saute un service épuisé au lieu de l'essayer pour rien.
//!
//! Sources (rien n'est inventé) :
//! - Groq renvoie à chaque réponse x-ratelimit-remaining-requests / x-ratelimit-limit-requests
//!   (requêtes du jour) et x-ratelimit-reset-requests (ex. « 2m59.56s »).
//! - OpenRouter : GET /api/v1/key → data.free_model_daily_requests {used, limit, remaining}.
//! - Partout : un 429/402 avec retry-after (ou « Retry after 41s » dans le texte) bloque le service.
//! - Les autres (Gemini, Pollinations…) : on compte juste les appels du jour.

use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Quota {
    /// Appels réussis aujourd'hui (comptés par l'appli).
    pub used_today: u32,
    /// Jour (UTC, en jours depuis 1970) du compteur.
    day: u64,
    /// Requêtes restantes et plafond, quand le service les donne.
    pub remaining: Option<u64>,
    pub limit: Option<u64>,
    /// Jetons restants et plafond (Groq, Cerebras : x-ratelimit-*-tokens).
    pub tokens_left: Option<u64>,
    pub tokens_limit: Option<u64>,
    /// Service bloqué jusqu'à cette heure (secondes Unix) : limite atteinte.
    pub blocked_until: u64,
}

impl Quota {
    /// Part restante (0 à 1) si le plafond est connu : la plus petite entre requêtes et jetons.
    pub fn fraction(&self) -> Option<f32> {
        let part = |r: Option<u64>, l: Option<u64>| match (r, l) {
            (Some(r), Some(l)) if l > 0 => Some((r as f32 / l as f32).clamp(0.0, 1.0)),
            _ => None,
        };
        match (part(self.remaining, self.limit), part(self.tokens_left, self.tokens_limit)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Rang pour le choix automatique : 0 = assez de jetons, 1 = presque vide (< 10 %), 2 = en pause.
    pub fn rank(&self) -> u8 {
        if self.wait_secs() > 0 {
            2
        } else if self.fraction().is_some_and(|f| f < 0.1) {
            1
        } else {
            0
        }
    }

    /// Secondes avant de pouvoir réessayer (0 = disponible).
    pub fn wait_secs(&self) -> u64 {
        self.blocked_until.saturating_sub(now())
    }
}

/// Clé = adresse du service (même clé que la bascule).
static QUOTAS: Mutex<BTreeMap<String, Quota>> = Mutex::new(BTreeMap::new());

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn with<R>(url: &str, f: impl FnOnce(&mut Quota) -> R) -> R {
    let mut map = QUOTAS.lock().unwrap_or_else(|e| e.into_inner());
    let q = map.entry(url.to_string()).or_default();
    let today = now() / 86_400;
    if q.day != today {
        // Nouveau jour UTC : les quotas journaliers repartent.
        *q = Quota { day: today, blocked_until: q.blocked_until, ..Default::default() };
    }
    f(q)
}

pub fn get(url: &str) -> Quota {
    with(url, |q| q.clone())
}

/// Lit « 2m59.56s », « 7.66s », « 1h2m3s » ou « 30 » en secondes (arrondi au-dessus).
pub fn parse_duration(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Ok(n) = s.parse::<f64>() {
        return Some(n.ceil() as u64);
    }
    let (mut total, mut num) = (0.0, String::new());
    for c in s.chars() {
        match c {
            '0'..='9' | '.' => num.push(c),
            'h' | 'm' | 's' => {
                let n: f64 = num.parse().ok()?;
                total += n * match c { 'h' => 3600.0, 'm' => 60.0, _ => 1.0 };
                num.clear();
            }
            _ => return None,
        }
    }
    num.is_empty().then_some(total.ceil() as u64)
}

/// Une réponse réussie : on compte l'appel et on lit les en-têtes de quota s'il y en a.
pub fn record_ok(url: &str, header: impl Fn(&str) -> Option<String>) {
    let num = |n: &str| header(n).and_then(|v| v.trim().parse::<u64>().ok());
    let remaining = num("x-ratelimit-remaining-requests").or_else(|| num("x-ratelimit-remaining-requests-day"));
    let limit = num("x-ratelimit-limit-requests").or_else(|| num("x-ratelimit-limit-requests-day"));
    let reset = header("x-ratelimit-reset-requests").and_then(|v| parse_duration(&v));
    let tokens = num("x-ratelimit-remaining-tokens").or_else(|| num("x-ratelimit-remaining-tokens-day"));
    let tokens_limit = num("x-ratelimit-limit-tokens").or_else(|| num("x-ratelimit-limit-tokens-day"));
    let tokens_reset = header("x-ratelimit-reset-tokens").and_then(|v| parse_duration(&v));
    with(url, |q| {
        q.used_today += 1;
        if remaining.is_some() {
            (q.remaining, q.limit) = (remaining, limit.or(q.limit));
        }
        if tokens.is_some() {
            (q.tokens_left, q.tokens_limit) = (tokens, tokens_limit.or(q.tokens_limit));
        }
        // Plus de requêtes ou plus de jetons : on le saute jusqu'à la remise à zéro.
        let req = match (remaining, reset) {
            (Some(0), Some(r)) => r,
            _ => 0,
        };
        let tok = match (tokens, tokens_reset) {
            (Some(t), Some(r)) if t < MIN_TOKENS => r,
            _ => 0,
        };
        q.blocked_until = if req.max(tok) > 0 { now() + req.max(tok) } else { 0 };
    });
}

/// En dessous, une réponse du chef ne passe plus (prompt + arbre de la place + réponse).
const MIN_TOKENS: u64 = 2_000;

/// Une limite atteinte (429/402) : le service est sauté pendant `secs` secondes.
pub fn record_limit(url: &str, secs: u64) {
    with(url, |q| {
        q.blocked_until = now() + secs;
        if q.limit.is_some() {
            q.remaining = Some(0);
        }
    });
}

/// OpenRouter : quota réel des modèles gratuits du jour (GET /api/v1/key).
pub fn refresh_openrouter(url: &str, key: &str) -> Result<Quota, String> {
    let v: Value = ureq::get("https://openrouter.ai/api/v1/key")
        .set("Authorization", &format!("Bearer {}", key.trim()))
        .timeout(std::time::Duration::from_secs(20))
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    let f = &v["data"]["free_model_daily_requests"];
    let (Some(rem), Some(lim)) = (f["remaining"].as_u64(), f["limit"].as_u64()) else {
        return Err("OpenRouter n'a pas donné le quota du jour".into());
    };
    Ok(with(url, |q| {
        (q.remaining, q.limit) = (Some(rem), Some(lim));
        if let Some(u) = f["used"].as_u64() {
            q.used_today = q.used_today.max(u as u32);
        }
        if rem == 0 {
            // Remise à zéro à minuit UTC.
            q.blocked_until = (now() / 86_400 + 1) * 86_400;
        }
        q.clone()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_blocked(url: &str) -> bool {
        get(url).wait_secs() > 0
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("2m59.56s"), Some(180));
        assert_eq!(parse_duration("7.66s"), Some(8));
        assert_eq!(parse_duration("1h0m0s"), Some(3600));
        assert_eq!(parse_duration("30"), Some(30));
        assert_eq!(parse_duration("bientôt"), None);
    }

    #[test]
    fn headers_fill_gauge_and_block_when_empty() {
        let url = "test://groq";
        record_ok(url, |n| match n {
            "x-ratelimit-remaining-requests" => Some("750".into()),
            "x-ratelimit-limit-requests" => Some("1000".into()),
            _ => None,
        });
        let q = get(url);
        assert_eq!((q.used_today, q.fraction()), (1, Some(0.75)));
        assert!(!is_blocked(url));
        record_ok(url, |n| match n {
            "x-ratelimit-remaining-requests" => Some("0".into()),
            "x-ratelimit-reset-requests" => Some("1m".into()),
            _ => None,
        });
        assert!(is_blocked(url));
        assert_eq!(get(url).fraction(), Some(0.0));
    }

    #[test]
    fn tokens_count_too() {
        let url = "test://tokens";
        record_ok(url, |n| match n {
            "x-ratelimit-remaining-requests" => Some("900".into()),
            "x-ratelimit-limit-requests" => Some("1000".into()),
            "x-ratelimit-remaining-tokens" => Some("500".into()),
            "x-ratelimit-limit-tokens" => Some("12000".into()),
            "x-ratelimit-reset-tokens" => Some("20s".into()),
            _ => None,
        });
        let q = get(url);
        assert!(q.fraction().unwrap() < 0.05, "la jauge suit les jetons quand ils sont plus bas");
        assert!(q.wait_secs() > 0 && q.rank() == 2, "presque plus de jetons : en pause");
        assert_eq!(get("test://neuf").rank(), 0);
    }

    #[test]
    fn limit_blocks() {
        record_limit("test://gemini", 40);
        assert!(get("test://gemini").wait_secs() > 30);
        assert!(!is_blocked("test://autre"));
    }
}
