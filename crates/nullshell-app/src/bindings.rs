//! Stable command IDs used by both Win32 and the disposable-window tests.
use crate::layout::Mode;
use nullshell_core::{Axis, Direction};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Pause,
    Focus(Direction),
    Swap(Direction),
    Grow(f64),
    Float,
    Split(Axis),
    Orient(Axis),
    Edge(Direction, i32),
    View(Mode),
    Balance,
    Rotate,
    Mirror,
    Lock,
    Undo,
    Save(u8),
    Load(u8),
    Decorations,
}

use Action::*;
use Direction::*;
pub const COMMANDS: &[(&str, &str, Action)] = &[
    ("pause_alt", "Ctrl+Alt+Shift+Esc", Pause),
    ("pause", "Ctrl+Alt+Shift+P", Pause),
    ("left", "Ctrl+Alt+H", Focus(Left)),
    ("swap_left", "Ctrl+Alt+Shift+H", Swap(Left)),
    ("down", "Ctrl+Alt+J", Focus(Down)),
    ("swap_down", "Ctrl+Alt+Shift+J", Swap(Down)),
    ("up", "Ctrl+Alt+K", Focus(Up)),
    ("swap_up", "Ctrl+Alt+Shift+K", Swap(Up)),
    ("right", "Ctrl+Alt+L", Focus(Right)),
    ("swap_right", "Ctrl+Alt+Shift+L", Swap(Right)),
    ("float", "Ctrl+Alt+Space", Float),
    ("next_vertical", "Ctrl+Alt+Shift+V", Split(Axis::Vertical)),
    (
        "next_horizontal",
        "Ctrl+Alt+Shift+B",
        Split(Axis::Horizontal),
    ),
    ("grow", "Ctrl+Alt+=", Grow(0.05)),
    ("shrink", "Ctrl+Alt+-", Grow(-0.05)),
    ("vertical", "Ctrl+Alt+V", Orient(Axis::Vertical)),
    ("horizontal", "Ctrl+Alt+B", Orient(Axis::Horizontal)),
    ("grow_left", "Ctrl+Alt+Left", Edge(Left, 1)),
    ("grow_right", "Ctrl+Alt+Right", Edge(Right, 1)),
    ("grow_up", "Ctrl+Alt+Up", Edge(Up, 1)),
    ("grow_down", "Ctrl+Alt+Down", Edge(Down, 1)),
    ("shrink_left", "Ctrl+Alt+Shift+Left", Edge(Left, -1)),
    ("shrink_right", "Ctrl+Alt+Shift+Right", Edge(Right, -1)),
    ("shrink_up", "Ctrl+Alt+Shift+Up", Edge(Up, -1)),
    ("shrink_down", "Ctrl+Alt+Shift+Down", Edge(Down, -1)),
    ("balance", "Ctrl+Alt+E", Balance),
    ("rotate", "Ctrl+Alt+R", Rotate),
    ("mirror", "Ctrl+Alt+I", Mirror),
    ("lock", "Ctrl+Alt+O", Lock),
    ("undo", "Ctrl+Alt+Z", Undo),
    ("bsp", "Ctrl+Alt+1", View(Mode::Bsp)),
    ("master", "Ctrl+Alt+2", View(Mode::Master)),
    ("grid", "Ctrl+Alt+3", View(Mode::Grid)),
    ("spiral", "Ctrl+Alt+4", View(Mode::Spiral)),
    ("monocle", "Ctrl+Alt+M", View(Mode::Monocle)),
    ("floating", "Ctrl+Alt+F", View(Mode::Floating)),
    ("save1", "Ctrl+Alt+Shift+1", Save(1)),
    ("save2", "Ctrl+Alt+Shift+2", Save(2)),
    ("save3", "Ctrl+Alt+Shift+3", Save(3)),
    ("load1", "Ctrl+Alt+7", Load(1)),
    ("load2", "Ctrl+Alt+8", Load(2)),
    ("load3", "Ctrl+Alt+9", Load(3)),
    ("decorations", "Ctrl+Alt+D", Decorations),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub id: i32,
    pub action: Action,
    pub label: String,
    pub flags: u32,
    pub vk: u32,
}
fn chord(text: &str) -> Option<(u32, u32)> {
    let normalized = text.to_ascii_uppercase();
    let mut parts = normalized.split('+').map(str::trim);
    let vk = match parts.next_back()? {
        "LEFT" => 37,
        "UP" => 38,
        "RIGHT" => 39,
        "DOWN" => 40,
        "SPACE" => 32,
        "ESC" => 27,
        "=" => 187,
        "-" => 189,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => u32::from(s.as_bytes()[0]),
        s => {
            s.strip_prefix('F')?
                .parse::<u32>()
                .ok()
                .filter(|k| (1..=12).contains(k))?
                + 111
        }
    };
    // MOD_ALT, MOD_CONTROL, MOD_SHIFT. Never claim typing keys on their own.
    let mut flags = 0;
    for part in parts {
        let mask = match part {
            "CTRL" => 2,
            "ALT" => 1,
            "SHIFT" => 4,
            _ => return None,
        };
        if flags & mask != 0 {
            return None;
        }
        flags |= mask;
    }
    (flags & 3 == 3).then_some((flags, vk))
}
pub fn bindings(mut custom: BTreeMap<String, String>) -> Result<Vec<Binding>, String> {
    let mut result = vec![];
    let mut used = BTreeSet::new();
    for (i, &(name, default, action)) in COMMANDS.iter().enumerate() {
        let label = custom.remove(name).unwrap_or_else(|| default.into());
        if action == Pause && label != default {
            return Err("Сочетания аварийной паузы фиксированы".into());
        }
        if label == "off" {
            continue;
        }
        let (flags, vk) =
            chord(&label).ok_or_else(|| format!("Недопустимое сочетание для {name}"))?;
        if !used.insert((flags, vk)) {
            return Err(format!("Повторное сочетание для {name}"));
        }
        result.push(Binding {
            id: 101 + i as i32,
            action,
            label,
            flags,
            vk,
        });
    }
    if let Some(key) = custom.keys().next() {
        return Err(format!("Неизвестная команда {key}"));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, DEFAULT};
    #[test]
    fn binding_validation_preserves_emergency_keys_and_command_ids() {
        let c = Config::parse(&format!(
            "{DEFAULT}vertical = \"Ctrl+Alt+F6\"\nmirror = \"off\""
        ))
        .unwrap();
        assert!(!c.bindings.iter().any(|b| b.action == Mirror));
        assert!(c.bindings.iter().any(|b| b.id == 116 && b.vk == 117));
        assert!(c.bindings.iter().any(|b| b.id == 130 && b.action == Undo));
        for entry in [
            "pause = 'off'",
            "vertical = 'B'",
            "vertical = 'Alt+Ctrl+B'",
            "missing = 'off'",
            "vertical = 'Ctrl+Alt+F13'",
        ] {
            assert!(Config::parse(&format!("{DEFAULT}{entry}")).is_err());
        }
    }
}
