//! What a panel is like, as it stands in the settings.

use crate::words::*;

#[derive(Clone, Debug)]
pub struct PanelConf {
    pub name: String,
    pub edge: &'static str,
    pub align: &'static str,
    pub width: i32,
    pub height: i32,
    pub pad: i32,
    pub gap: i32,
    pub round: i32,
    pub back: Option<u32>,
    pub text: Option<u32>,
    pub hover: bool,
    pub volume: bool,
    /// It shows what say says.
    pub message: bool,
    pub hide: i32,
    pub dim: i32,
    pub solid: i32,
    pub tab_size: i32,
    pub tab_font: i32,
    pub tab_icon: i32,
    pub col_tab: Option<u32>,
    pub col_line: Option<u32>,
    /// The pages stand in a list at the left, so wide.
    pub list: i32,
    /// Behind the pages in that list, and the open one.
    pub col_list: Option<u32>,
    pub col_open: Option<u32>,
    /// Behind what is in a page.
    pub col_page: Option<u32>,
    pub tabs: Vec<Tab>,
    /// It is one of ours, for this part of Windows.
    pub part: &'static str,
    /// What the user changed about one of ours.
    pub changes: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct Tab {
    pub name: String,
    pub icon: String,
    pub open: String,
    /// Small words, in a list.
    pub more: String,
    /// Room above it.
    pub apart: bool,
    pub rows: Vec<Vec<String>>,
    pub width: i32,
    pub height: i32,
}

/// Everything that can stand in a panel.
pub const PANEL_SETTINGS: &[&str] = &[
    "edge",
    "align",
    "width",
    "height",
    "padding",
    "gap",
    "rounding",
    "open_on_hover",
    "open_on_volume",
    "open_on_message",
    "hide_after",
    "dim",
    "opacity",
    "col.background",
    "col.text",
    "tab",
    "tab_width",
    "tab_height",
    "tab_size",
    "tab_font_size",
    "col.tab",
    "col.tab_line",
    "tab_list",
    "tab_text",
    "tab_apart",
    "col.tab_background",
    "col.tab_active",
    "col.page",
    "tab_icon_size",
    "row",
];

impl PanelConf {
    pub fn new(name: &str) -> PanelConf {
        PanelConf {
            name: name.to_string(),
            edge: "top",
            align: "center",
            width: 420,
            height: 0,
            pad: 16,
            gap: 10,
            round: 20,
            back: None,
            text: None,
            hover: false,
            volume: false,
            message: false,
            hide: 1500,
            dim: 0,
            solid: 100,
            tab_size: 0,
            tab_font: 0,
            tab_icon: 0,
            col_tab: None,
            col_line: None,
            list: 0,
            col_list: None,
            col_open: None,
            col_page: None,
            tabs: Vec::new(),
            part: "",
            changes: Vec::new(),
        }
    }

    /// The page that settings belong to: the last that was named.
    fn page(&mut self) -> &mut Tab {
        if self.tabs.is_empty() {
            self.tabs.push(Tab::default());
        }
        self.tabs.last_mut().expect("there is one now")
    }

    /// Changes one setting. It gives nothing if there is none with that name.
    pub fn set(&mut self, name: &str, value: &str) -> Option<Done> {
        Some(self.try_set(name, value).transpose()?.map(|_| ()))
    }

    fn try_set(&mut self, name: &str, value: &str) -> Result<Option<()>, String> {
        match name {
            "edge" => self.edge = one_of(value, &["top", "bottom", "left", "right", "middle"])?,
            "align" => self.align = one_of(value, &["start", "center", "end"])?,
            "width" => self.width = whole(value, 20, 4000)?,
            "height" => self.height = whole(value, 0, 4000)?,
            "padding" => self.pad = whole(value, 0, 200)?,
            "gap" => self.gap = whole(value, 0, 200)?,
            "rounding" => self.round = whole(value, 0, 200)?,
            "open_on_hover" => self.hover = yes_no(value)?,
            "open_on_volume" => self.volume = yes_no(value)?,
            "open_on_message" => self.message = yes_no(value)?,
            "hide_after" => self.hide = whole(value, 200, 60000)?,
            "dim" => self.dim = whole(value, 0, 90)?,
            "opacity" => self.solid = whole(value, 10, 100)?,
            "col.background" => self.back = Some(colour(value)?),
            "col.text" => self.text = Some(colour(value)?),
            "tab" => {
                let mut part = pieces(value).into_iter();
                let mut next = || part.next().unwrap_or_default();
                let tab = Tab { name: next(), icon: next(), open: next(), ..Tab::default() };
                let wrong = glyph(&tab.icon).and(glyph(&tab.open));
                self.tabs.push(tab);
                wrong?;
            }
            "tab_width" => self.page().width = whole(value, 20, 4000)?,
            "tab_height" => self.page().height = whole(value, 0, 4000)?,
            "tab_size" => self.tab_size = whole(value, 20, 300)?,
            "tab_font_size" => self.tab_font = whole(value, 6, 60)?,
            "col.tab" => self.col_tab = Some(colour(value)?),
            "col.tab_line" => self.col_line = Some(colour(value)?),
            "tab_list" => self.list = whole(value, 0, 1000)?,
            "tab_text" => {
                self.page().more = value.to_string();
                check_text(value)?
            }
            "tab_apart" => self.page().apart = yes_no(value)?,
            "col.tab_background" => self.col_list = Some(colour(value)?),
            "col.tab_active" => self.col_open = Some(colour(value)?),
            "col.page" => self.col_page = Some(colour(value)?),
            "tab_icon_size" => self.tab_icon = whole(value, 6, 60)?,
            "row" => {
                let row = pieces(value);
                self.page().rows.push(row);
            }
            _ => return Ok(None),
        }
        Ok(Some(()))
    }
}
