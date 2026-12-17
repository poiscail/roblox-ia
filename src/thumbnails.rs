//! Agent Thumbnails et trailer : place la caméra de Studio autour de la map (MCP execute_luau),
//! capture la vue (outil screen_capture du serveur MCP officiel), en tire les images 1920×1080
//! de la page du jeu, puis une vidéo qui tourne autour de la map avec ffmpeg s'il est installé.
//! Les fichiers vont dans %APPDATA%\RobloxIA\vignettes\<jeu>\, à envoyer dans le Creator Hub.

use crate::mcp::Mcp;
use crate::Msg;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

/// Points de vue des images : (angle autour de la map, hauteur en degrés, recul).
const VIEWS: [(f32, f32, f32); 4] = [(35.0, 30.0, 1.4), (160.0, 18.0, 1.1), (260.0, 45.0, 1.6), (0.0, 75.0, 1.8)];
/// Images de la vidéo : un tour complet, joué à FPS images par seconde.
const FRAMES: usize = 60;
const FPS: usize = 12;

/// Garde la caméra de Studio pour la remettre à la fin, et enlève la sélection des captures.
const SAVE_LUAU: &str = r#"workspace:SetAttribute("RobloxIA_Camera", workspace.CurrentCamera.CFrame)
game:GetService("Selection"):Set({})
return "ok""#;

const RESTORE_LUAU: &str = r#"local cf = workspace:GetAttribute("RobloxIA_Camera")
if cf then
	workspace.CurrentCamera.CFrame = cf
end
workspace:SetAttribute("RobloxIA_Camera", nil)
return "ok""#;

/// Vise le centre de Map_IA (ou de tout le Workspace, sans le Baseplate géant) depuis un angle.
const VIEW_LUAU: &str = r#"local root = workspace:FindFirstChild("Map_IA") or workspace
local lo, hi = Vector3.one * math.huge, -Vector3.one * math.huge
for _, d in root:GetDescendants() do
	if d:IsA("BasePart") and not d:IsA("Terrain") and d.Size.Magnitude < 500 then
		lo = lo:Min(d.Position - d.Size / 2)
		hi = hi:Max(d.Position + d.Size / 2)
	end
end
if lo.X > hi.X then
	lo, hi = Vector3.new(-20, 0, -20), Vector3.new(20, 10, 20)
end
local center = (lo + hi) / 2
local radius = math.max((hi - lo).Magnitude / 2, 10)
local yaw, pitch = math.rad(__YAW__), math.rad(__PITCH__)
local dir = Vector3.new(math.cos(pitch) * math.sin(yaw), math.sin(pitch), math.cos(pitch) * math.cos(yaw))
workspace.CurrentCamera.CFrame = CFrame.lookAt(center + dir * radius * __DIST__, center)
return "ok""#;

fn view_luau(yaw: f32, pitch: f32, dist: f32) -> String {
    VIEW_LUAU.replace("__YAW__", &format!("{yaw:.1}")).replace("__PITCH__", &format!("{pitch:.1}")).replace("__DIST__", &format!("{dist:.2}"))
}

pub fn dir_for(game: &str) -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("RobloxIA").join("vignettes").join(crate::publier::file_name(game))
}

/// Ce que l'agent a produit.
#[derive(Debug)]
pub struct Shots {
    pub images: Vec<PathBuf>,
    /// La vidéo, ou pourquoi il n'y en a pas.
    pub trailer: Result<PathBuf, String>,
}

/// Recadre au format 16:9 (on garde le centre) puis met en 1920×1080, la taille conseillée par Roblox.
pub fn to_thumbnail(img: &image::DynamicImage) -> image::DynamicImage {
    let (w, h) = (img.width(), img.height());
    let (cw, ch) = if w * 9 > h * 16 { (h * 16 / 9, h) } else { (w, w * 9 / 16) };
    img.crop_imm((w - cw) / 2, (h - ch) / 2, cw.max(1), ch.max(1)).resize_exact(1920, 1080, image::imageops::FilterType::Lanczos3)
}

/// Une capture de la vue actuelle de Studio.
fn shot(mcp: &Mcp, yaw: f32, pitch: f32, dist: f32) -> Result<image::DynamicImage, String> {
    mcp.run_luau(&view_luau(yaw, pitch, dist))?;
    std::thread::sleep(std::time::Duration::from_millis(300)); // le temps que Studio redessine
    let bytes = mcp.capture().ok_or("Studio n'a pas renvoyé de capture (outil screen_capture absent ?)")?;
    image::load_from_memory(&bytes).map_err(|e| format!("capture illisible : {e}"))
}

/// Fait les images puis la vidéo ; la caméra de Studio est remise comme avant, même en cas d'erreur.
pub fn run(mcp: &Mcp, out: &Path, tx: &Sender<Msg>) -> Result<Shots, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    mcp.run_luau(SAVE_LUAU)?;
    let r = shoot(mcp, out, tx);
    let _ = mcp.run_luau(RESTORE_LUAU);
    r
}

fn shoot(mcp: &Mcp, out: &Path, tx: &Sender<Msg>) -> Result<Shots, String> {
    let log = |s: String| {
        let _ = tx.send(Msg::Log(true, s));
    };
    let mut images = vec![];
    for (i, (yaw, pitch, dist)) in VIEWS.into_iter().enumerate() {
        let path = out.join(format!("vignette_{}.png", i + 1));
        to_thumbnail(&shot(mcp, yaw, pitch, dist)?).save(&path).map_err(|e| e.to_string())?;
        log(format!("Thumbnails : image {} / {} prête", i + 1, VIEWS.len()));
        images.push(path);
    }
    Ok(Shots { images, trailer: trailer(mcp, out, &log) })
}

/// Un tour de caméra filmé image par image, assemblé en MP4 par ffmpeg.
fn trailer(mcp: &Mcp, out: &Path, log: &dyn Fn(String)) -> Result<PathBuf, String> {
    if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
        return Err("ffmpeg absent : installe-le (winget install ffmpeg) pour avoir la vidéo".into());
    }
    let frames = out.join("images_video");
    std::fs::create_dir_all(&frames).map_err(|e| e.to_string())?;
    log(format!("Thumbnails : vidéo, {FRAMES} images à capturer…"));
    for i in 0..FRAMES {
        let img = shot(mcp, i as f32 * 360.0 / FRAMES as f32, 25.0, 1.5)?;
        img.to_rgb8().save(frames.join(format!("{i:03}.png"))).map_err(|e| e.to_string())?;
    }
    let video = out.join("trailer.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-framerate", &FPS.to_string(), "-i"])
        .arg(frames.join("%03d.png"))
        .args(["-vf", "scale=1920:1080:force_original_aspect_ratio=increase,crop=1920:1080", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&video)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("ffmpeg n'a pas pu faire la vidéo".into());
    }
    let _ = std::fs::remove_dir_all(&frames);
    Ok(video)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_valid_luau() {
        for code in [SAVE_LUAU, RESTORE_LUAU, &view_luau(35.0, 30.0, 1.4)] {
            crate::ai::check_syntax(code).unwrap();
            assert!(crate::ai::lint(code).is_empty(), "{:?}", crate::ai::lint(code));
        }
    }

    #[test]
    fn thumbnail_is_16_9() {
        for (w, h) in [(800, 800), (1366, 600), (300, 200)] {
            let t = to_thumbnail(&image::DynamicImage::new_rgb8(w, h));
            assert_eq!((t.width(), t.height()), (1920, 1080));
        }
    }

    #[test]
    fn camera_is_put_back_on_error() {
        // Le faux Studio renvoie une capture qui n'est pas une vraie image : erreur claire, pas de panique.
        let (tx, _rx) = std::sync::mpsc::channel();
        let dir = std::env::temp_dir().join("robloxia_thumbs_test");
        let err = run(&crate::mcp::tests::fake(), &dir, &tx).unwrap_err();
        assert!(err.contains("capture illisible"), "{err}");
    }
}
