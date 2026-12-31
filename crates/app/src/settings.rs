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
    pub maximized: [bool; 2],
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
            maximized: [false; 2],
        }
    }
}
pub fn name_fits(s: &str) -> bool {
    // The RAOP service label also carries a 12-digit prefix and '@'.
    // Leave room in a 63-byte DNS label, including for UTF-8 receiver names.
    s.len() <= 48 && s.chars().count() <= 32
}

pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && name_fits(s)
        && !s.starts_with('-')
        && s.chars().all(|c| c.is_alphanumeric() || " _-".contains(c))
}
pub fn valid_position(position: &[f32; 4]) -> bool {
    // A monitor may have a negative origin. Only sizes must be positive.
    position.iter().all(|v| v.is_finite()) && position[2] > 0. && position[3] > 0.
}
fn directory() -> io::Result<PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(root).join("mirrway"))
}
fn decode(data: &[u8]) -> Settings {
    serde_json::from_slice::<Settings>(data)
        .ok()
        .filter(|s| {
            valid_name(&s.name)
                && s.volume <= 100
                && s.positions.iter().flatten().all(valid_position)
        })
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
        self.save_in(&directory()?)
    }
    fn save_in(&self, dir: &std::path::Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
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
            r#"{"enabled":true,"positions":[[0,0,0,480],null]}"#,
            r#"{"enabled":true,"positions":[null,[0,0,640,-1]]}"#,
            r#"{"enabled":true,"positions":[null,[1e100,0,640,480]]}"#,
            "{",
        ] {
            assert!(!decode(input.as_bytes()).enabled);
        }
        assert!(!valid_name("a\nPIN"));
        assert!(!valid_name(" -unsafe"));
        assert!(!valid_name("room.local"));
        assert!(!valid_name("bad@name"));
        assert!(!valid_name("会議室　1"));
        assert!(!valid_name("test\u{200b}1"));
        assert!(!valid_name("Room 🎵"));
        assert!(valid_name("ミラーリング 1_A-2"));
        assert!(valid_name("教室 2-A"));
        assert!(valid_name(&"室".repeat(16)));
        assert!(!valid_name(&"室".repeat(17)));
        assert!(!valid_name(&"a".repeat(33)));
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

    #[test]
    fn saves_replaces_and_resets_without_touching_the_user_profile() {
        let path = std::env::temp_dir().join(format!(
            "mirrway-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        let file = path.join("settings.json");
        let s = Settings {
            name: "会議室 A".into(),
            volume: 25,
            mute: true,
            english: true,
            top: true,
            enabled: true,
            positions: [Some([-1200., 40., 460., 640.]), None],
            maximized: [false, true],
        };
        s.save_in(&path).unwrap();
        let r = decode(&fs::read(&file).unwrap());
        assert_eq!(r.positions, s.positions);
        assert_eq!(r.maximized, s.maximized);
        assert!(r.enabled && r.english && r.top && r.mute);
        assert_eq!(r.name, s.name);
        assert_eq!(r.volume, 25);
        Settings::default().save_in(&path).unwrap();
        let clean = decode(&fs::read(&file).unwrap());
        assert!(!clean.enabled);
        assert_eq!(clean.positions, [None; 2]);
        fs::remove_file(file).unwrap();
        fs::remove_dir(path).unwrap();
    }
}
