//! Skins of Microsoft-account players and head avatars from skin files.
//! Used by 百宝箱 → 下载正版玩家的皮肤 / 皮肤头像生成器.

use super::net;
use serde_json::Value;

/// Download the current skin PNG of a Java Edition player by name.
pub fn fetch_skin(name: &str) -> Result<Vec<u8>, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 16 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("这不是一个有效的 ID……".into());
    }
    let (code, prof) = net::get_json_with(&format!("https://api.mojang.com/users/profiles/minecraft/{name}"), &[]).map_err(|e| e.to_string())?;
    match code {
        200 => {}
        204 | 404 => return Err(format!("找不到正版玩家 {name}")),
        429 => return Err("获取皮肤太过频繁，请 5 分钟之后再试！".into()),
        c => return Err(format!("Mojang 接口返回 {c}")),
    }
    let id = prof["id"].as_str().ok_or("Mojang 接口返回的数据不完整")?;
    let (code, sess) = net::get_json_with(&format!("https://sessionserver.mojang.com/session/minecraft/profile/{id}"), &[]).map_err(|e| e.to_string())?;
    if code == 429 {
        return Err("获取皮肤太过频繁，请 5 分钟之后再试！".into());
    }
    let b64 = sess["properties"].as_array().and_then(|a| a.iter().find(|p| p["name"] == "textures")).and_then(|p| p["value"].as_str()).ok_or("该玩家没有皮肤信息")?;
    use base64::Engine;
    let tex: Value = serde_json::from_slice(&base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let url = tex["textures"]["SKIN"]["url"].as_str().ok_or("该玩家使用的是默认皮肤")?;
    let url = url.replacen("http://", "https://", 1);
    let (code, bytes) = net::get_raw(&url, &[]).map_err(|e| e.to_string())?;
    if code != 200 {
        return Err(format!("下载皮肤失败（{code}）"));
    }
    Ok(bytes)
}

/// Front face + hat layer of a 64×32 / 64×64 skin, scaled (nearest) to `size`.
pub fn head_png(skin: &[u8], size: u32) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(skin).map_err(|e| format!("无法读取图片：{e}"))?.to_rgba8();
    let (w, h) = img.dimensions();
    if w != 64 || (h != 64 && h != 32) {
        return Err("图片的大小不正确！请确认你选择了正确的文件！".into());
    }
    let mut face = image::RgbaImage::new(8, 8);
    for y in 0..8 {
        for x in 0..8 {
            let base = *img.get_pixel(8 + x, 8 + y);
            let hat = *img.get_pixel(40 + x, 8 + y);
            let a = hat[3] as u32;
            let mix = |i: usize| ((hat[i] as u32 * a + base[i] as u32 * (255 - a)) / 255) as u8;
            face.put_pixel(x, y, image::Rgba([mix(0), mix(1), mix(2), 255]));
        }
    }
    let size = size.clamp(8, 1024);
    let big = image::imageops::resize(&face, size, size, image::imageops::FilterType::Nearest);
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(big).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn head_from_skin() {
        let mut skin = image::RgbaImage::new(64, 64);
        skin.put_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(skin).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let head = image::load_from_memory(&super::head_png(&png, 64).unwrap()).unwrap().to_rgba8();
        assert_eq!(head.dimensions(), (64, 64));
        assert_eq!(head.get_pixel(0, 0)[0], 255);
        assert!(super::head_png(&png[..10], 64).is_err());
    }
}
