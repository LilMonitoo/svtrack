use iced::{Element, Length, widget::{button, column, pick_list, rule::horizontal, scrollable, text}};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub theme: Option<String>,
    #[serde(skip)]
    pub saved_popup: Option<String>,
    pub tracker_pref: TrackerPref,
    pub layout_pref: TeamLayoutPref,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, Eq, PartialEq)]
pub enum TrackerPref {
    #[default]
    VtlLol,
    TrackerGG,
}

impl std::fmt::Display for TrackerPref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let str = match self {
            TrackerPref::VtlLol => "Vtl.lol",
            TrackerPref::TrackerGG => "Tracker.gg",
        };

        write!(f, "{}", str)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, Eq, PartialEq)]
pub enum TeamLayoutPref {
    #[default]
    Horizontal,
    Vertical,
}

impl std::fmt::Display for TeamLayoutPref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let str = match self {
            TeamLayoutPref::Horizontal => "Horizontal",
            TeamLayoutPref::Vertical => "Vertical",
        };

        write!(f, "{}", str)
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    ThemeSelected(iced::Theme),
    TrackerSelected(TrackerPref),
    LayoutSelected(TeamLayoutPref),
    SaveSettings,
}

fn settings_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| std::env::current_exe().ok()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_default())
        .join("svTrack")
        .join("settings.json")
}

fn theme_by_name(name: &str) -> Option<iced::Theme> {
    iced::Theme::ALL.iter()
        .find(|t| t.to_string() == name)
        .cloned()
}

fn theme_name(theme: &iced::Theme) -> String {
    theme.to_string()
}

impl Settings {
    pub fn load() -> Self {
        fs::read_to_string(settings_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = settings_path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&path, json).map_err(|e| e.to_string())
    }

    pub fn theme(&self) -> Option<iced::Theme> {
        self.theme.as_deref().and_then(theme_by_name)
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::ThemeSelected(theme) => self.theme = Some(theme_name(&theme)),
            Message::TrackerSelected(tracker) => self.tracker_pref = tracker,
            Message::LayoutSelected(layout) => self.layout_pref = layout,
            Message::SaveSettings => {
                match self.save() {
                    Ok(_) => {
                        self.saved_popup = Some(String::from("Settings Saved!"));
                    }
                    Err(e) => {
                        self.saved_popup = Some(format!("Failed to save due to the following error: {}", e));
                    }
                }
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let theme_picklist = pick_list(iced::Theme::ALL, self.theme(), Message::ThemeSelected)
            .placeholder("Choose a theme..");

        let trackers = [
            TrackerPref::VtlLol,
            TrackerPref::TrackerGG,
        ];

        let tracker_picklist = pick_list(trackers, Some(self.tracker_pref.clone()), Message::TrackerSelected);

        let layouts = [
            TeamLayoutPref::Horizontal,
            TeamLayoutPref::Vertical,
        ];

        let layout_picklist = pick_list(layouts, Some(self.layout_pref.clone()), Message::LayoutSelected);

        let mut popup_row = iced::widget::row::Row::new().padding(5);

        if let Some(saved) = &self.saved_popup {
            popup_row = popup_row.push(text(saved).width(Length::Fill))
        }

        let content = column![
            popup_row,
            text("Settings Menu").size(28),
            horizontal(2),
            text("App Theme").size(22),
            text("Set the app theme."),
            theme_picklist,
            text("Tracker Page Preference").size(22),
            text("Select tracker page to be taken for when you click on a visible player's name."),
            tracker_picklist,
            text("Team Layout Preference").size(22),
            text("Select which way you want the teams to be layed out."),
            layout_picklist,
            text("Click Save to permanently save your changes for when you launch the app again."),
            button("Save").on_press(Message::SaveSettings),
        ]
        .spacing(10);

        let content_scrollable = scrollable(content);
        content_scrollable.into()
    }
}
