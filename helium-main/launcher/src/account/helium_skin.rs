//! Change the selected account's skin using its existing Minecraft session.
use super::*;
use std::io::{self, Read};

pub fn selected() -> Result<Account, String> {
    Accounts::load()
        .selected()
        .cloned()
        .ok_or_else(|| crate::i18n::tr("Sign in and select a Minecraft account first.").into())
}

pub fn friend_proof(challenge: &str) -> Result<String,String> {
    let nonce = challenge.strip_prefix("hefriend").ok_or("Invalid friend sign-in request")?;
    if nonce.len()!=32 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid friend sign-in request".into());
    }
    let account=selected()?;
    super::session::join_server(&account.uuid,challenge)?;
    Ok(account.name)
}

pub fn apply(expected: &str, variant: &str) -> Result<(), String> {
    let mut png = Vec::new();
    io::stdin()
        .take(65537)
        .read_to_end(&mut png)
        .map_err(|e| e.to_string())?;
    apply_png(expected, variant, &png)
}

pub fn apply_png(expected: &str, variant: &str, png: &[u8]) -> Result<(), String> {
    if !matches!(variant, "classic" | "slim") {
        return Err("Unknown skin model".into());
    }
    if png.len() > 65536
        || png.get(16..20) != Some(&64_u32.to_be_bytes())
        || ![32_u32, 64]
            .iter()
            .any(|h| png.get(20..24) == Some(&h.to_be_bytes()))
    {
        return Err("Choose a 64×32 or 64×64 PNG skin".into());
    }
    image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let (ep, secret) = online(expected)?;
    let boundary = format!(
        "helium-{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{variant}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n").into_bytes();
    body.extend_from_slice(png);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let url = format!("{}/minecraft/profile/skins", ep.minecraft);
    let response = bearer(request_to("POST", &url), &secret.minecraft_token)
        .set(
            "Content-Type",
            &format!("multipart/form-data; boundary={boundary}"),
        )
        .send_bytes(&body);
    match response {
        Ok(r) if (200..300).contains(&r.status()) => Ok(()),
        Err(ureq::Error::Status(code, _)) => {
            Err(format!("Minecraft rejected the skin (HTTP {code})."))
        }
        _ => Err("Could not confirm the skin change with Minecraft.".into()),
    }
}

fn online(expected: &str) -> Result<(Endpoints, Secrets), String> {
    let mut accounts = Accounts::load();
    if accounts.offline_account().is_some()
        || accounts.selected().is_none_or(|a| a.uuid != expected)
    {
        return Err("The selected account changed. Reopen the skin library.".into());
    }
    let ep = Endpoints::live();
    let pass =
        launch(&ep, client_id().as_deref(), store(), &mut accounts).map_err(|e| e.to_string())?;
    accounts.save_renewed()?;
    let (who, secret) = pass
        .session
        .ok_or("Sign in to the selected account again.")?;
    if who.uuid != expected || !secret.owns {
        return Err("The selected account changed.".into());
    }
    Ok((ep, secret))
}

pub fn profile() -> serde_json::Value {
    let accounts = Accounts::load();
    match accounts.playing() {
        Some(a) => serde_json::json!({"name":a.name,"uuid":a.uuid,
            "online": accounts.local_player().is_none() && accounts.offline_account().is_none() && secrets_in(store(), &a.uuid).is_some_and(|s| s.owns)}),
        None => serde_json::json!({"name":"Local player","uuid":"local","online":false}),
    }
}

pub fn capes(expected: &str, choice: Option<&str>) -> Result<serde_json::Value, String> {
    let (ep, secrets) = online(expected)?;
    let get = || -> Result<serde_json::Value, String> {
        let url = format!("{}/minecraft/profile", ep.minecraft);
        let profile: serde_json::Value = bearer(request_to("GET", &url), &secrets.minecraft_token)
            .call()
            .map_err(|_| "Could not load Minecraft capes.")?
            .into_json()
            .map_err(|_| "Invalid Minecraft profile.")?;
        if profile["id"]
            .as_str()
            .is_none_or(|id| id.replace('-', "") != expected)
        {
            return Err("Minecraft profile changed.".into());
        }
        Ok(profile["capes"].clone())
    };
    let owned = get()?;
    if let Some(id) = choice {
        let url = format!("{}/minecraft/profile/capes/active", ep.minecraft);
        let response = if id == "none" {
            bearer(request_to("DELETE", &url), &secrets.minecraft_token).call()
        } else {
            if !owned
                .as_array()
                .is_some_and(|all| all.iter().any(|c| c["id"].as_str() == Some(id)))
            {
                return Err("Choose a cape owned by this Minecraft account.".into());
            }
            bearer(request_to("PUT", &url), &secrets.minecraft_token)
                .send_json(serde_json::json!({"capeId":id}))
        };
        response.map_err(|_| "Minecraft could not change the cape.")?;
        return get();
    }
    Ok(owned)
}

pub fn look_path(uuid: &str, slot: &str) -> Option<(std::path::PathBuf, String)> {
    wardrove::selected_texture(uuid, slot)
}

pub fn launch_look(uuid: &str) -> Vec<(&'static str, String)> {
    let mut env = Vec::new();
    if let Some((path, model)) = look_path(uuid, "skin") {
        env.push(("HORIZON_OFFLINE_SKIN", path.to_string_lossy().into_owned()));
        env.push(("HORIZON_OFFLINE_SKIN_MODEL", model));
    }
    if let Some((path, _)) = look_path(uuid, "cape") {
        env.push(("HORIZON_OFFLINE_CAPE", path.to_string_lossy().into_owned()));
    }
    env
}
