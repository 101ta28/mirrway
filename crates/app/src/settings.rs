use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::PathBuf,
};

#[derive(Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    pub volume: u8,
    pub mute: bool,
    pub english: bool,
    pub top: bool,
    pub enabled: bool,
    pub positions: [Option<[f32; 4]>; 2],
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            name: "mirrway".into(),
            volume: 65,
            mute: false,
            english: false,
            top: false,
            enabled: false,
            positions: [None; 2],
        }
    }
}
pub fn valid_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 32
        && !s.starts_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b" _-".contains(&c))
}
fn directory() -> io::Result<PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(root).join("mirrway"))
}
fn decode(data: &[u8]) -> Settings {
    serde_json::from_slice::<Settings>(data)
        .ok()
        .filter(|s| valid_name(&s.name) && s.volume <= 100)
        .unwrap_or_default()
}
impl Settings {
    pub fn load() -> Self {
        let Ok(file) = directory().and_then(|p| fs::File::open(p.join("settings.json"))) else {
            return Self::default();
        };
        let mut data = Vec::new();
        if file.take(8193).read_to_end(&mut data).is_err() || data.len() > 8192 {
            return Self::default();
        }
        decode(&data)
    }
    pub fn save(&self) -> io::Result<()> {
        let dir = directory()?;
        fs::create_dir_all(&dir)?;
        let temp = dir.join(format!("{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temp, dir.join("settings.json"))
    }
    pub fn gain(&self) -> u8 {
        if self.mute { 0 } else { self.volume }
    }
}
pub fn export(text: String) -> io::Result<()> {
    let dir = directory()?;
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("diagnostics.txt"), text)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_config_never_enables_receiver() {
        for input in [
            r#"{"enabled":true,"name":"-pw"}"#,
            r#"{"enabled":true,"volume":200}"#,
            "{",
        ] {
            assert!(!decode(input.as_bytes()).enabled);
        }
        assert!(!valid_name("a\nPIN"));
        let settings = Settings {
            mute: true,
            enabled: true,
            name: "Room 1".into(),
            ..Default::default()
        };
        let read = decode(&serde_json::to_vec(&settings).unwrap());
        assert!(read.enabled);
        assert_eq!(read.gain(), 0);
        assert_eq!(read.name, "Room 1");
    }
}
