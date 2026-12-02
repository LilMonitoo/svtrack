pub fn read_lockfile() -> Result<(u16, String), String> {
    let local_appdata = std::env::var("LOCALAPPDATA").map_err(|_| "LOCALAPPDATA not found".to_string())?;
    let lockfile_path = format!("{}\\Riot Games\\Riot Client\\Config\\lockfile", local_appdata);
    let info = std::fs::read_to_string(&lockfile_path).map_err(|_| "Could not read lockfile.".to_string())?;

    let split: Vec<&str> = info.trim().split(':').collect();

    // let pid: u32 = split[1].parse().map_err(|_| "Invalid PID".to_string())?;
    let port: u16 = split[2].parse().map_err(|_| "Invalid Port".to_string())?;
    let password = split[3].to_string();

    Ok((port, password))
}

pub fn read_shooter_log() -> Result<(String, String, String), String> {
    let local_appdata = std::env::var("LOCALAPPDATA").map_err(|_| "LOCALAPPDATA not found".to_string())?;
    let path = format!("{}\\VALORANT\\Saved\\Logs\\ShooterGame.log", local_appdata);
    let info = std::fs::read_to_string(&path).map_err(|_| "Could not read ShooterGame.log".to_string())?;

    let mut re = regex::Regex::new(r"https://glz-(.+?)-1\.(.+?)\.a\.pvp\.net").map_err(|e| e.to_string())?;
    let last = re.captures_iter(&info).last().ok_or("Could not find region/shard in ShooterGame.log")?;
    let region = last.get(1).ok_or("ShooterGame.log region capture missing")?.as_str().to_string();
    let shard = last.get(2).ok_or("ShooterGame.log shard capture missing")?.as_str().to_string();

    re = regex::Regex::new(r"CI server version:\s*(.+)").map_err(|e| e.to_string())?;
    let version = match re.captures(&info) {
        Some(cap) => {
            cap.get(1).ok_or("ShooterGame.log version capture missing")?.as_str().trim().to_string()
        }
        None => {
            return Err("Could not find client version in ShooterGame.log".to_string())
        }
    };

    Ok((region, shard, version))
}
