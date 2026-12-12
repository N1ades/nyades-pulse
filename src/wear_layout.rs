//! Offline design data for the documented HarmonyOS TypeScript watch-face configuration.
//! This is not a D3 transport or a native watch renderer.
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::SystemTime,
};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Classic,
    Vibrant,
}
impl Style {
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Vibrant => "Vibrant",
        }
    }
}
#[derive(Clone, Copy, Default)]
enum Large {
    #[default]
    Heart,
    Battery,
    Activity,
}
#[derive(Clone, Copy, Default)]
pub struct Design {
    pub style: Style,
    large: Large,
}
impl Design {
    pub fn cycle_large(&mut self) {
        self.large = match self.large {
            Large::Heart => Large::Battery,
            Large::Battery => Large::Activity,
            Large::Activity => Large::Heart,
        };
    }
    pub fn large_name(self) -> &'static str {
        match self.large {
            Large::Heart => "Heart rate",
            Large::Battery => "Battery",
            Large::Activity => "Activity",
        }
    }
    pub fn json(self) -> String {
        // Numeric official enums, not HarmonyOS source code or a sideload package.
        let (style, extra) = match self.style {
            Style::Classic => (3, ""),
            Style::Vibrant => (
                2,
                "    \"top_left\": { \"defaultOptions\": 14, \"options\": [14] },\n",
            ),
        };
        let large = match self.large {
            Large::Heart => 65,
            Large::Battery => 73,
            Large::Activity => 62,
        };
        format!(
            "{{\n  \"defaultStyle\": {style},\n  \"isCurrentAppFormsOnly\": false,\n  \"containers\": {{\n{extra}    \"bottom_left\": {{ \"defaultOptions\": {large}, \"options\": [{large}] }},\n    \"middle_right\": {{ \"defaultOptions\": 14, \"options\": [14] }},\n    \"bottom_right\": {{ \"defaultOptions\": 7, \"options\": [7] }}\n  }}\n}}\n"
        )
    }
    pub fn export(self, dir: &Path) -> Result<PathBuf, String> {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let ts = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis();
        let file = dir.join(format!(
            "{}-{ts}.json",
            self.style.label().to_ascii_lowercase()
        ));
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)
            .map_err(|e| e.to_string())?;
        f.write_all(self.json().as_bytes())
            .and_then(|()| f.sync_all())
            .map_err(|e| e.to_string())?;
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classic_and_vibrant_match_distinct_supported_slots() {
        let c = Design::default().json();
        assert!(c.contains("\"defaultStyle\": 3"));
        assert!(!c.contains("top_left"));
        assert!(c.contains("bottom_left"));
        let v = Design {
            style: Style::Vibrant,
            ..Design::default()
        }
        .json();
        assert!(v.contains("\"defaultStyle\": 2"));
        assert!(v.contains("top_left"));
    }
    #[test]
    fn selected_large_widget_uses_2x2_enum_and_exports_no_device_command() {
        let mut d = Design::default();
        d.cycle_large();
        let data = d.json();
        assert!(data.contains("\"defaultOptions\": 73"));
        assert!(!data.contains("addWatchFace"));
        assert!(!data.contains("address"));
        assert!(!data.contains(".hwt"));
    }
}
