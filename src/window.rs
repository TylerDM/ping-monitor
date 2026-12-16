//! The window opened from the tray icon: a Stats tab (the default) with a
//! latency and packet-loss chart, and a Settings tab with the update card.
//!
//! WinUI 3 through `windows-reactor`, laid out like a Windows 11 Settings
//! page: Mica backdrop, the type ramp (Title 28, Body Strong 14, Body 14,
//! Caption 12), cards on the 4px grid, one accent button per area.

use crate::app::Message as AppMessage;
use crate::chart;
use crate::config::{self, Config};
use crate::fonts;
use crate::history::History;
use crate::update::{self, Release};
use std::cell::RefCell;
use std::rc::Rc;
use windows_reactor::*;

const ICON_ICO: &[u8] = include_bytes!("../assets/app.ico");

/// Initial client size, in DIPs.
const WIDTH: f64 = 840.0;
const HEIGHT: f64 = 640.0;
const PAGE_PADDING: f64 = 24.0;
const CARD_PADDING: f64 = 16.0;
/// Roughly everything on the Stats tab above and below the chart: title bar
/// 48, tabs 40, page padding 40, stat tiles 82, chart card chrome 66, gap 16.
/// The chart is drawn at the window height minus this, and a Viewbox absorbs
/// the difference.
const STATS_CHROME: f64 = 292.0;
const MIN_CHART_HEIGHT: f64 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Stats,
    Settings,
}

/// What the Updates card shows.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    Failed(String),
}

/// The application state the window shows. The window is re-rendered when
/// `revision` changes; the rest isn't compared.
#[derive(Clone)]
pub struct WindowInput {
    pub revision: u64,
    pub history: Rc<RefCell<History>>,
    pub config: Config,
    /// The tab to show, and a count that changes with each request.
    pub tab_request: (Tab, u64),
    pub update: UpdateStatus,
    pub settings_error: Option<String>,
    /// Read from Windows, not the config file: Task Manager can change it too.
    pub start_at_sign_in: bool,
    pub app: Callback<AppMessage>,
}

impl PartialEq for WindowInput {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision && self.app == other.app
    }
}

/// The Settings tab's fields, as edited.
#[derive(Clone, Debug, PartialEq)]
struct Form {
    host: String,
    interval_ms: Option<f64>,
    family: Option<usize>,
    weight: Option<usize>,
    start_at_sign_in: bool,
}

impl Form {
    fn new(config: &Config, families: &[String], start_at_sign_in: bool) -> Self {
        Self {
            host: config.host.clone(),
            interval_ms: Some(config.interval_ms.into()),
            family: families
                .iter()
                .position(|name| name.eq_ignore_ascii_case(&config.font_family)),
            weight: fonts::WEIGHTS
                .iter()
                .enumerate()
                .min_by_key(|(_, (weight, _))| weight.abs_diff(config.font_weight))
                .map(|(i, _)| i),
            start_at_sign_in,
        }
    }
}

pub struct MainWindow {
    tab: Tab,
    seen_request: u64,
    families: Vec<String>,
    /// The settings as saved, and as being edited.
    saved: Form,
    form: Form,
    form_error: Option<String>,
    size: WindowSize,
    icon_path: Option<String>,
}

#[derive(Clone)]
pub enum Message {
    SelectTab(Option<Rc<str>>),
    Resized(WindowSize),
    Host(Rc<str>),
    Interval(Option<f64>),
    Family(Option<usize>),
    Weight(Option<usize>),
    StartAtSignIn(bool),
    Save,
    Revert,
    CheckForUpdates,
    InstallUpdate,
}

/// The window icon must be a file, so the embedded .ico is written to the
/// temp folder.
fn write_window_icon() -> Option<String> {
    let dir = std::env::temp_dir().join("PingMonitor");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("app.ico");
    std::fs::write(&path, ICON_ICO).ok()?;
    path.to_str().map(str::to_string)
}

impl MainWindow {
    fn save(&mut self, input: &WindowInput) {
        self.form_error = None;
        let host = self.form.host.trim().to_string();
        if host.is_empty() {
            self.form_error = Some("Enter a host name or IP address.".into());
            return;
        }
        let range = f64::from(config::MIN_INTERVAL_MS)..=f64::from(config::MAX_INTERVAL_MS);
        let interval_ms = match self.form.interval_ms {
            Some(ms) if ms.fract() == 0.0 && range.contains(&ms) => ms as u32,
            _ => {
                self.form_error = Some(format!(
                    "The ping interval must be a whole number of milliseconds between {} and {}.",
                    config::MIN_INTERVAL_MS,
                    config::MAX_INTERVAL_MS
                ));
                return;
            }
        };
        let Some(font_family) = self.form.family.and_then(|i| self.families.get(i)) else {
            self.form_error = Some("Choose a font for the icon.".into());
            return;
        };
        let font_weight = self
            .form
            .weight
            .and_then(|i| fonts::WEIGHTS.get(i))
            .map_or(400, |(weight, _)| *weight);

        input.app.call(AppMessage::ApplySettings {
            config: Config {
                host,
                interval_ms,
                font_family: font_family.clone(),
                font_weight,
            },
            start_at_sign_in: self.form.start_at_sign_in,
        });
    }
}

impl Component for MainWindow {
    type Input = WindowInput;
    type Message = Message;

    fn create(input: &WindowInput, _context: &ComponentContext<Self>) -> Self {
        let families = fonts::families();
        let saved = Form::new(&input.config, &families, input.start_at_sign_in);
        Self {
            tab: input.tab_request.0,
            seen_request: input.tab_request.1,
            form: saved.clone(),
            saved,
            families,
            form_error: None,
            size: WindowSize {
                width: WIDTH,
                height: HEIGHT,
            },
            icon_path: write_window_icon(),
        }
    }

    fn input_changed(&mut self, input: &WindowInput, _context: &ComponentContext<Self>) {
        if input.tab_request.1 != self.seen_request {
            self.seen_request = input.tab_request.1;
            self.tab = input.tab_request.0;
        }
        // Follow saved changes. Unsaved edits are kept unless a save just
        // went through.
        let saved = Form::new(&input.config, &self.families, input.start_at_sign_in);
        if saved != self.saved {
            if self.form == self.saved || input.settings_error.is_none() {
                self.form = saved.clone();
            }
            self.saved = saved;
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::SelectTab(text) => match text.as_deref() {
                Some("Stats") => self.tab = Tab::Stats,
                Some("Settings") => self.tab = Tab::Settings,
                _ => {}
            },
            Message::Resized(size) => self.size = size,
            Message::Host(host) => self.form.host = host.to_string(),
            Message::Interval(ms) => self.form.interval_ms = ms,
            Message::Family(index) => self.form.family = index,
            Message::Weight(index) => self.form.weight = index,
            Message::StartAtSignIn(on) => self.form.start_at_sign_in = on,
            Message::Save => self.save(context.input()),
            Message::Revert => {
                self.form = self.saved.clone();
                self.form_error = None;
            }
            Message::CheckForUpdates => context.input().app.call(AppMessage::CheckForUpdates),
            Message::InstallUpdate => context.input().app.call(AppMessage::InstallUpdate),
        }
    }

    fn view(&self, input: &WindowInput, context: &mut ViewContext<Self>) -> View {
        context.window_title("Ping Tray Monitor");
        let mut visuals = WindowVisuals::new()
            .backdrop(SystemBackdrop::Mica)
            .client_size(WIDTH, HEIGHT)
            .constraints(WindowConstraints {
                min_width: Some(640.0),
                min_height: Some(520.0),
                ..Default::default()
            });
        if let Some(path) = &self.icon_path {
            visuals = visuals.icon(path.as_str());
        }
        context.window_visuals(visuals);
        let resized = context.callback(Message::Resized);
        context.on_window_size(resized);

        let tabs = SelectorBar::new()
            .margin(Thickness::new(PAGE_PADDING - 8.0, 0.0, PAGE_PADDING, 0.0))
            .items((
                SelectorBarItem::new()
                    .text("Stats")
                    .is_selected(self.tab == Tab::Stats),
                SelectorBarItem::new()
                    .text("Settings")
                    .is_selected(self.tab == Tab::Settings),
            ))
            .on_selected_text_changed(context.callback(Message::SelectTab))
            .grid_row(1);

        let padded = |page: View| {
            Border::new()
                .padding(Thickness::new(
                    PAGE_PADDING,
                    16.0,
                    PAGE_PADDING,
                    PAGE_PADDING,
                ))
                .content(page)
        };
        // Stats fits the window; Settings scrolls only if the window is too
        // short for the form.
        let page: View = match self.tab {
            Tab::Stats => padded(self.stats_page(input)).grid_row(2).into(),
            Tab::Settings => ScrollViewer::new()
                .grid_row(2)
                .content(padded(self.settings_page(input, context)))
                .into(),
        };

        Grid::new()
            .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
            .children((
                TitleBar::new().title("Ping Tray Monitor").grid_row(0),
                tabs,
                page,
            ))
            .into()
    }
}

impl MainWindow {
    fn stats_page(&self, input: &WindowInput) -> View {
        let mut history = input.history.borrow_mut();
        let samples = history.as_slice();

        let summary = crate::history::summarize(samples.iter());

        let ms = |value: Option<u32>| value.map_or("–".to_string(), |v| format!("{v} ms"));
        let now = match samples.last() {
            Some(last) => last
                .rtt_ms
                .map_or("Lost".to_string(), |v| format!("{v} ms")),
            None => "–".to_string(),
        };
        let tiles: Vec<View> = [
            ("Now", now),
            ("Average", ms(summary.and_then(|s| s.avg_ms))),
            ("Minimum", ms(summary.and_then(|s| s.min_ms))),
            ("Maximum", ms(summary.and_then(|s| s.max_ms))),
            (
                "Packet loss",
                summary.map_or("–".to_string(), |s| format_pct(s.loss_pct)),
            ),
        ]
        .into_iter()
        .enumerate()
        .map(|(column, (label, value))| {
            StackPanel::new()
                .spacing(2.0)
                .grid_column(column as i32)
                .children((
                    caption(label),
                    TextBlock::new()
                        .text(value)
                        .font_size(20.0)
                        .font_weight(FontWeight::SEMI_BOLD),
                ))
                .into()
        })
        .collect();

        let chart_width = self.size.width - 2.0 * PAGE_PADDING - 2.0 * (CARD_PADDING + 1.0);
        let chart_height = (self.size.height - STATS_CHROME).max(MIN_CHART_HEIGHT);

        // The chart card takes whatever height is left, so the page never
        // scrolls. The chart is drawn at an estimate of that size and a
        // Viewbox stretches it the last few pixels to fill the card exactly.
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .row_spacing(16.0)
            .children((
                Border::new().grid_row(0).content(card(
                    Grid::new()
                        .columns([GridLength::STAR; 5])
                        .column_spacing(12.0)
                        .children(tiles),
                )),
                Border::new().grid_row(1).content(card(
                    Grid::new()
                        .rows([GridLength::Auto, GridLength::STAR])
                        .row_spacing(12.0)
                        .children((
                            chart::legend(),
                            Viewbox::new()
                                .stretch(Stretch::Fill)
                                .grid_row(1)
                                .content(chart::view(samples, chart_width, chart_height)),
                        )),
                )),
            ))
            .into()
    }

    fn settings_page(&self, input: &WindowInput, context: &mut ViewContext<Self>) -> View {
        let dirty = self.form != self.saved;
        let weights: Vec<&str> = fonts::WEIGHTS.iter().map(|(_, name)| *name).collect();

        let mut sections: Vec<View> = Vec::new();
        if let Some(error) = &input.settings_error {
            sections.push(
                InfoBar::new()
                    .title("Settings not saved")
                    .message(error.as_str())
                    .severity(InfoBarSeverity::Error)
                    .is_open(true)
                    .into(),
            );
        }

        sections.push(section(
            "Ping",
            card(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Pixel(200.0)])
                    .column_spacing(12.0)
                    .children((
                        TextBox::new()
                            .header("Host name or IP address")
                            .placeholder_text("For example, 1.1.1.1")
                            .text(self.form.host.as_str())
                            .on_text_changed(context.callback(Message::Host)),
                        NumberBox::new()
                            .header("Interval (milliseconds)")
                            .minimum(config::MIN_INTERVAL_MS.into())
                            .maximum(config::MAX_INTERVAL_MS.into())
                            .small_change(250.0)
                            .value(self.form.interval_ms)
                            .on_value_changed(context.callback(Message::Interval))
                            .grid_column(1),
                    )),
            ),
        ));

        sections.push(section(
            "Tray icon",
            card(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Pixel(200.0)])
                    .column_spacing(12.0)
                    .children((
                        ComboBox::new()
                            .header("Font")
                            .items_source(self.families.iter().map(String::as_str))
                            .selected_index(self.form.family)
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .on_selection_changed(context.callback(Message::Family)),
                        ComboBox::new()
                            .header("Weight")
                            .items_source(weights)
                            .selected_index(self.form.weight)
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .on_selection_changed(context.callback(Message::Weight))
                            .grid_column(1),
                    )),
            ),
        ));

        sections.push(section(
            "Startup",
            card(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto])
                    .column_spacing(16.0)
                    .children((
                        StackPanel::new()
                            .spacing(2.0)
                            .vertical_alignment(VerticalAlignment::Center)
                            .children((
                                body("Start Ping Tray Monitor when I sign in"),
                                caption(
                                    "Task Manager's Startup apps page controls the same switch.",
                                ),
                            )),
                        ToggleSwitch::new()
                            .is_on(self.form.start_at_sign_in)
                            .vertical_alignment(VerticalAlignment::Center)
                            .on_toggled(context.callback(Message::StartAtSignIn))
                            .grid_column(1),
                    )),
            ),
        ));

        let mut actions: Vec<View> = vec![
            Button::new()
                .style(ButtonStyle::Accent)
                .min_width(96.0)
                .is_enabled(dirty)
                .on_click(context.message(Message::Save))
                .content("Save")
                .into(),
            Button::new()
                .min_width(96.0)
                .is_enabled(dirty)
                .on_click(context.message(Message::Revert))
                .content("Cancel")
                .into(),
        ];
        if let Some(error) = &self.form_error {
            actions.push(
                TextBlock::new()
                    .text(error.as_str())
                    .foreground(ThemeBrush::SystemCritical)
                    .text_wrapping(TextWrapping::Wrap)
                    .vertical_alignment(VerticalAlignment::Center)
                    .into(),
            );
        }
        sections.push(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children(actions)
                .into(),
        );

        // The Store keeps its copies up to date, so the packaged build only
        // shows the version.
        sections.push(if crate::package::is_packaged() {
            section("About", card(Self::version_text()))
        } else {
            section("Updates", self.update_card(input, context))
        });

        StackPanel::new()
            .spacing(24.0)
            .max_width(1000.0)
            .children(sections)
            .into()
    }

    fn version_text() -> TextBlock {
        body(&format!("Ping Tray Monitor {}", update::CURRENT_VERSION))
    }

    fn update_card(&self, input: &WindowInput, context: &mut ViewContext<Self>) -> View {
        let version = Self::version_text();
        let check = |enabled: bool| -> View {
            Button::new()
                .is_enabled(enabled)
                .on_click(context.message(Message::CheckForUpdates))
                .content("Check for updates")
                .into()
        };
        let (status, command): (String, View) = match &input.update {
            UpdateStatus::Idle => (
                "Ping Tray Monitor checks for a new version every day.".into(),
                check(true),
            ),
            UpdateStatus::Checking => ("Checking for updates…".into(), check(false)),
            UpdateStatus::UpToDate => ("You have the latest version.".into(), check(true)),
            UpdateStatus::Available(release) => (
                format!(
                    "Version {} is available. Installing it restarts Ping Tray Monitor.",
                    release.version
                ),
                Button::new()
                    .style(ButtonStyle::Accent)
                    .on_click(context.message(Message::InstallUpdate))
                    .content("Install update")
                    .into(),
            ),
            UpdateStatus::Downloading(release) => (
                format!("Downloading version {}…", release.version),
                ProgressRing::new().width(24.0).height(24.0).into(),
            ),
            UpdateStatus::Failed(error) => (format!("Couldn't update: {error}"), check(true)),
        };
        card(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(16.0)
                .children((
                    StackPanel::new()
                        .spacing(2.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((version, caption(&status))),
                    Border::new()
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_column(1)
                        .content(command),
                )),
        )
    }
}

fn format_pct(pct: f32) -> String {
    if pct == pct.round() {
        format!("{pct:.0}%")
    } else {
        format!("{pct:.1}%")
    }
}

/// A Body Strong heading over a card.
fn section(heading: &str, content: View) -> View {
    StackPanel::new()
        .spacing(8.0)
        .children((
            TextBlock::new()
                .text(heading)
                .font_size(14.0)
                .font_weight(FontWeight::SEMI_BOLD),
            content,
        ))
        .into()
}

/// A Settings-style card: the layer fill and stroke, 4px corners and 16px
/// padding.
fn card(content: impl Into<View>) -> View {
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .corner_radius(4.0)
        .padding(CARD_PADDING)
        .content(content)
        .into()
}

fn body(text: &str) -> TextBlock {
    TextBlock::new()
        .text(text)
        .font_size(14.0)
        .text_wrapping(TextWrapping::Wrap)
}

pub fn caption(text: &str) -> TextBlock {
    TextBlock::new()
        .text(text)
        .font_size(12.0)
        .text_wrapping(TextWrapping::Wrap)
        .opacity(0.75)
}
