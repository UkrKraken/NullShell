use crate::strings as s;
use nullshell_core::{Axis, Gaps, Ratio, Rect};
use serde::Deserialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub const DEFAULT: &str = include_str!("../../../config/default.toml");
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Split {
    Automatic,
    Horizontal,
    Vertical,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    schema_version: u32,
    theme: Theme,
    tiling: Tiling,
    #[serde(default)]
    controls: Controls,
    #[serde(default)]
    hotkeys: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tiling {
    inner_gap: u32,
    outer_gap: u32,
    split_ratio: f64,
    default_split: Split,
    #[serde(default)]
    border_width: Option<u32>,
    #[serde(default)]
    border_color: Option<String>,
    #[serde(default)]
    exclude: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Controls {
    pub mouse: bool,
    pub drag_gaps: bool,
    pub focus_follows_mouse: bool,
    pub smart_gaps: bool,
    pub hints: bool,
    pub edge_step: u32,
    pub double_click: bool,
    pub decorations_toggle: bool,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            mouse: true,
            drag_gaps: true,
            focus_follows_mouse: false,
            smart_gaps: false,
            hints: true,
            edge_step: 32,
            double_click: true,
            decorations_toggle: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub controls: Controls,
    pub bindings: Vec<crate::bindings::Binding>,
    pub border_width: u32,
    pub border_color: u32,
    pub exclude: Vec<String>,
    pub theme: Theme,
    pub ratio: Ratio,
    gaps: Gaps,
    split: Split,
}

pub fn pixels(dip: u32, dpi: u32) -> u32 {
    ((u64::from(dip) * u64::from(dpi) + 48) / 96).min(u64::from(u32::MAX)) as u32
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim_start_matches('\u{feff}');
        let raw: Raw = toml::from_str(text).map_err(|e| {
            let offset = e.span().map_or(0, |span| span.start.min(text.len()));
            let line = 1 + text.as_bytes()[..offset]
                .iter()
                .filter(|&&b| b == b'\n')
                .count();
            format!("{} {line} · {}", s::LINE, e.message())
        })?;
        if raw.schema_version != 1 {
            return Err(s::SCHEMA.into());
        }
        let t = raw.tiling;
        if t.inner_gap.max(t.outer_gap) > 256 {
            return Err(s::GAP_ERROR.into());
        }
        let border_width = t.border_width.unwrap_or(1);
        if border_width > 5 {
            return Err(s::BORDER_WIDTH.into());
        }
        let border_color = t
            .border_color
            .as_deref()
            .unwrap_or("#FFFFFF")
            .strip_prefix('#')
            .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|v| u32::from_str_radix(v, 16).ok())
            .ok_or(s::BORDER_COLOR)?;
        if t.exclude
            .iter()
            .any(|name| name.contains(['/', '\\']) || !name.to_lowercase().ends_with(".exe"))
        {
            return Err(s::EXCLUDE_ERROR.into());
        }
        if !(1..=256).contains(&raw.controls.edge_step) {
            return Err("edge_step должен быть от 1 до 256 DIP".into());
        }
        Ok(Self {
            bindings: crate::bindings::bindings(raw.hotkeys)?,
            controls: raw.controls,
            border_width,
            border_color,
            exclude: t.exclude.into_iter().map(|s| s.to_lowercase()).collect(),
            theme: raw.theme,
            ratio: Ratio::new(t.split_ratio).ok_or(s::RATIO_ERROR)?,
            gaps: Gaps {
                inner: t.inner_gap,
                outer: t.outer_gap,
            },
            split: t.default_split,
        })
    }

    pub fn gaps(&self, dpi: u32) -> Gaps {
        Gaps {
            inner: pixels(self.gaps.inner, dpi),
            outer: pixels(self.gaps.outer, dpi),
        }
    }

    pub fn axis(&self, rect: Rect) -> Axis {
        match self.split {
            Split::Automatic => rect.long_axis(),
            Split::Vertical => Axis::Vertical,
            Split::Horizontal => Axis::Horizontal,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::parse(DEFAULT).expect("validated embedded default.toml")
    }
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other(s::TOO_LARGE));
    }
    Ok(bytes)
}

fn write_atomic(path: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if replace {
            fs::rename(&tmp, path)
        } else {
            // Create without overwriting a config concurrently created by the user.
            fs::hard_link(&tmp, path)?;
            fs::remove_file(&tmp)
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub struct Store {
    pub directory: PathBuf,
}

impl Store {
    pub fn save_profile(&self, slot: u8, shape: &str) -> io::Result<()> {
        write_atomic(
            &self.directory.join(format!("layout-{slot}.txt")),
            shape.as_bytes(),
            true,
        )
    }
    pub fn profile(&self, slot: u8) -> Option<String> {
        String::from_utf8(read(&self.directory.join(format!("layout-{slot}.txt"))).ok()?).ok()
    }

    pub fn path(&self) -> PathBuf {
        self.directory.join("config.toml")
    }

    pub fn load(&self) -> Result<Config, String> {
        let bytes = read(&self.path()).map_err(|e| e.to_string())?;
        let config = Config::parse(std::str::from_utf8(&bytes).map_err(|_| s::UTF8)?)?;
        let cached = self.directory.join("last-good.toml");
        if read(&cached).ok().as_ref() != Some(&bytes)
            && let Err(err) = write_atomic(&cached, &bytes, true)
        {
            self.log(
                "config.cache_failed",
                err.raw_os_error().unwrap_or_default(),
            );
        }
        Ok(config)
    }

    pub fn fallback(&self) -> Config {
        read(&self.directory.join("last-good.toml"))
            .ok()
            .and_then(|bytes| Config::parse(std::str::from_utf8(&bytes).ok()?).ok())
            .unwrap_or_default()
    }

    pub fn initialize(&self) -> Result<Config, String> {
        fs::create_dir_all(&self.directory).map_err(|e| e.to_string())?;
        if !self.path().try_exists().map_err(|e| e.to_string())? {
            write_atomic(&self.path(), DEFAULT.as_bytes(), false).map_err(|e| e.to_string())?;
        }
        self.load()
    }

    pub fn reset(&self) -> io::Result<()> {
        let bytes = read(&self.path())?;
        write_atomic(&self.directory.join("config.toml.bak"), &bytes, true)?;
        write_atomic(&self.path(), DEFAULT.as_bytes(), true)
    }

    /// Only constant event tags and numeric error codes are written here.
    pub fn log(&self, event: &'static str, code: i32) {
        let path = self.directory.join("nullshell.log");
        if fs::metadata(&path).is_ok_and(|m| m.len() >= 256 * 1024)
            && fs::rename(&path, self.directory.join("nullshell.log.1")).is_err()
        {
            return;
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{event} {code:#x}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn earlier_configs_get_a_white_border_and_no_exclusions() {
        let old = DEFAULT.split("border_width").next().unwrap();
        assert_eq!(Config::parse(old).unwrap(), Config::default());
        for bad in [
            "border_width = 6",
            r##"border_color = "#FFFF""##,
            r#"exclude = ["C:/bin/a.exe"]"#,
        ] {
            assert!(Config::parse(&format!("{old}{bad}")).is_err());
        }
        let c = Config::parse(&format!("{old}exclude = [\"GAME.EXE\"]")).unwrap();
        assert_eq!(c.exclude, ["game.exe"]);
    }

    #[test]
    fn validate_schema_and_units() {
        for (before, after) in [
            ("version = 1", "version = 2"),
            ("dark", "neon"),
            ("0.5", "nan"),
            ("0.5", "0.851"),
            ("inner_gap = 8", "inner_gap = 257"),
            ("outer_gap", "outer"),
            ("automatic", "other"),
            ("[tiling]", "enabled = true\n[tiling]"),
        ] {
            assert!(
                Config::parse(&DEFAULT.replace(before, after)).is_err(),
                "{after}"
            );
        }
        assert!(Config::parse("[").is_err());
        assert_eq!(
            Config::default().gaps(120),
            Gaps {
                inner: 10,
                outer: 10
            }
        );
        assert_eq!(pixels(8, 144), 12);
        assert_eq!(pixels(8, 192), 16);
    }

    #[test]
    fn invalid_reload_does_not_replace_user_file_and_reset_backs_it_up() {
        let directory = std::env::temp_dir().join(format!(
            "nullshell-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let store = Store { directory };
        let active = store.initialize().unwrap();
        assert_eq!(active, store.initialize().unwrap());
        fs::write(store.path(), DEFAULT.replace("dark", "light")).unwrap();
        assert_eq!(store.load().unwrap().theme, Theme::Light);
        fs::write(store.path(), "invalid").unwrap();
        assert!(store.initialize().is_err());
        assert_eq!(store.fallback().theme, Theme::Light);
        assert_eq!(fs::read_to_string(store.path()).unwrap(), "invalid");
        store.reset().unwrap();
        assert_eq!(
            fs::read_to_string(store.directory.join("config.toml.bak")).unwrap(),
            "invalid"
        );
        assert_eq!(store.load().unwrap(), active);
        store.reset().unwrap();
        fs::remove_dir_all(store.directory).unwrap();
    }
}
