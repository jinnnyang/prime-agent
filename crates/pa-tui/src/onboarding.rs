// @fork-change: remove-mandatory-login | MODIFY | symbols=onboarding module docs | why=Describe the provider-first onboarding flow in the module docs | ref=cbac26f88
//! First-run onboarding surface: the brand mark over its animated lab field, the welcome line, and
//! the flow panels the first-run flow mounts inside the block. [`OnboardingChoice`] is the reusable
//! question panel. A startup model that is ready skips to the trace question (TS `immediate: true`);
//! no usable model runs the provider-first flow (TS `runOnboardingFlow`).

use crate::keybindings::KeybindingsManager;
use crate::keys::KeyId;
use crate::onboarding_choice::{OnboardingChoice, OnboardingChoiceOption, OnboardingChoiceOptions};
// @fork-change: remove-mandatory-login | MODIFY | symbols=onboarding imports | why=The welcome action row was removed; the welcome picker owns provider choice | ref=cbac26f88
use crate::onboarding_flow::{welcome_rows, OnboardingPanel};
use crate::theme::{Theme, ThemeColor};
use crate::{Line, Span};
use ratatui::style::{Color, Modifier, Style};

pub const TRACE_OPT_IN_PROMPT: &str = "Share agent traces with Prime Intellect?";
const TRACE_OPT_IN_DESCRIPTION: &str = "Trace sharing helps us train better open-source models and improve the open agent ecosystem for everyone.";
const TRACE_OPT_IN_NOTE: &str = "You can change this anytime with /traces.";
/// Choice rows: `Share` opts in (index 0), `Not now` keeps traces off.
const CHOICES: [&str; 2] = ["Share", "Not now"];

pub(crate) fn trace_question_options() -> Vec<OnboardingChoiceOption> {
    CHOICES
        .iter()
        .map(|label| OnboardingChoiceOption {
            label: (*label).to_string(),
            detail: None,
        })
        .collect()
}

pub(crate) fn trace_question_config() -> OnboardingChoiceOptions {
    OnboardingChoiceOptions {
        prompt: Some(TRACE_OPT_IN_PROMPT.to_string()),
        description: Some(TRACE_OPT_IN_DESCRIPTION.to_string()),
        note: Some(TRACE_OPT_IN_NOTE.to_string()),
        row_width: None,
    }
}

pub const TEAM_QUESTION_PROMPT: &str = "Which account should Prime Agent use?";
pub const PERSONAL_ACCOUNT_LABEL: &str = "Personal account";

/// The team question's rows: the personal account first, then one row per
/// team with its slug as the dim `@detail` identifier.
pub(crate) fn team_question_options(
    teams: &[crate::auth_panel::PrimeTeamOption],
) -> Vec<OnboardingChoiceOption> {
    let mut options = vec![OnboardingChoiceOption {
        label: PERSONAL_ACCOUNT_LABEL.to_string(),
        detail: None,
    }];
    options.extend(teams.iter().map(|team| {
        OnboardingChoiceOption {
            // Provider-supplied rows get the control-character scrub.
            label: crate::menu_panel::scrub_controls(&team.name),
            detail: team
                .slug
                .clone()
                .map(|slug| crate::menu_panel::scrub_controls(&slug)),
        }
    }));
    options
}

pub(crate) fn team_question_config() -> OnboardingChoiceOptions {
    OnboardingChoiceOptions {
        prompt: Some(TEAM_QUESTION_PROMPT.to_string()),
        description: None,
        note: None,
        row_width: None,
    }
}

const LOGO_LINES: [&str; 7] = [
    "                 ▗▄▄█▀",
    "   ███▄       ▗▄███▀",
    "  ▗█▛▐█▙   ▗▄█▀▗█▀",
    " ▗█▛ ▟██▙▄██▛ ▟▛",
    " ▗▟▌ ▐███▛▘▗▄█▖",
    "▟███▄  ▄▄▟███▀",
    "▜█▛▀▘  ▜█▛▀▘",
];
const LOGO_WIDTH: usize = 22;
const LOGO_INDENT: usize = 5;
const HIGHLIGHT_LIFT: f64 = 0.08;

#[derive(Clone)]
struct SplashCell {
    character: char,
    tone: ThemeColor,
    priority: u8,
}

fn cell(character: char, tone: ThemeColor, priority: u8) -> SplashCell {
    SplashCell {
        character,
        tone,
        priority,
    }
}

/// The outcome of one onboarding key press.
pub enum OnboardingDecision {
    /// Enter on a choice row: the index of the selected option.
    Selected(usize),
    /// Cancel: the flow completed without an answer.
    Cancelled,
    /// Exit keys while onboarding owns the pane: quit the app.
    Exit,

    // @fork-change: remove-mandatory-login | DELETE | symbols=OnboardingDecision::Begin | why=The welcome screen now answers Pick directly instead of a Prime login action | ref=cbac26f88
    /// A picker's answer (provider list or model list).
    Pick(crate::onboarding_flow::ProviderPick),
}

// @fork-change: remove-mandatory-login | MODIFY | symbols=OnboardingScreen | why=Track welcome paragraphs, mouse row offset, and flow warnings | ref=cbac26f88
/// The onboarding pane state: the animation frame, the mounted flow panel, and whether the welcome
/// paragraphs ride above a mounted picker.
#[derive(Debug)]
pub struct OnboardingScreen {
    frame: u64,
    /// The mounted flow panel (the flow never nests its panels, so one slot
    /// covers the sequence).
    panel: Option<OnboardingPanel>,
    /// Render the two welcome paragraphs above a mounted Providers picker (welcome screen only).
    show_welcome_rows: bool,
    /// Block row where the mounted panel's first line sits, recorded at render time so a mouse
    /// report's row maps to the panel's own rows.
    panel_top: usize,
    /// A flow warning (for example a failed model-list fetch) shown above the mounted picker.
    notice: Option<String>,
}

// @fork-change: remove-mandatory-login | MODIFY | symbols=OnboardingScreen::default | why=Initialize the welcome, mouse, and notice fields | ref=cbac26f88
impl Default for OnboardingScreen {
    fn default() -> Self {
        Self {
            frame: 0,
            panel: Some(OnboardingPanel::Question(OnboardingChoice::new(
                trace_question_options(),
                None,
                trace_question_config(),
            ))),
            show_welcome_rows: false,
            panel_top: 0,
            notice: None,
        }
    }
}

impl OnboardingScreen {
    /// The model-ready branch's splash (TS `immediate: true`): the trace
    /// question mounts directly under the brand mark.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    // @fork-change: remove-mandatory-login | MODIFY | symbols=OnboardingScreen::with_panel,OnboardingScreen::welcome,OnboardingScreen::with_notice,OnboardingScreen::mount_panel | why=Mount the provider-first welcome picker and model picker panels | ref=cbac26f88
    /// A bare panel host (no welcome paragraphs): used for the post-auth model picker.
    #[must_use]
    pub fn with_panel(panel: OnboardingPanel) -> Self {
        Self {
            frame: 0,
            panel: Some(panel),
            show_welcome_rows: false,
            panel_top: 0,
            notice: None,
        }
    }

    /// The full flow's welcome splash: the brand mark, the two description paragraphs, and the
    /// provider picker (with the pinned "Continue without signing in" row) mounted underneath.
    #[must_use]
    pub fn welcome(options: Vec<crate::onboarding_flow::ProviderPickerOption>) -> Self {
        Self {
            frame: 0,
            panel: Some(OnboardingPanel::Providers(
                crate::onboarding_flow::ProviderPicker::welcome(options),
            )),
            show_welcome_rows: true,
            panel_top: 0,
            notice: None,
        }
    }

    /// Show a flow warning above the mounted picker (used when the provider's model list cannot
    /// be used and the flow returns to the provider picker).
    #[must_use]
    pub fn with_notice(mut self, notice: String) -> Self {
        self.notice = Some(notice);
        self
    }

    /// Mount one flow panel; the welcome paragraphs and notice only belong to the welcome picker.
    pub fn mount_panel(&mut self, panel: OnboardingPanel) {
        self.panel = Some(panel);
        self.show_welcome_rows = false;
        self.notice = None;
    }

    // @fork-change: remove-mandatory-login | MODIFY | symbols=OnboardingScreen::blocked_kind | why=The welcome screen always mounts a provider picker panel | ref=cbac26f88
    pub(crate) fn blocked_kind(&self) -> Option<crate::program_status::BlockedKind> {
        use crate::program_status::BlockedKind;
        match self.panel.as_ref()? {
            OnboardingPanel::Auth { panel, .. } => panel.needs_input().then_some(BlockedKind::Auth),
            OnboardingPanel::Question(_)
            | OnboardingPanel::TeamQuestion { .. }
            | OnboardingPanel::Providers(_) => Some(BlockedKind::Question),
        }
    }

    pub fn tick(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    /// Handle one key id. `None` keeps the pane waiting. `osc_sink` carries a
    /// copy's OSC 52 fallback (the login dialog's URL copy).
    // @fork-change: remove-mandatory-login | MODIFY | symbols=OnboardingScreen::handle_key | why=The welcome screen's keys now route through the mounted provider picker | ref=cbac26f88
    pub(crate) fn handle_key(
        &mut self,
        key: &KeyId,
        kb: &KeybindingsManager,
        osc_sink: &mut crate::clipboard::OscSink,
    ) -> Option<OnboardingDecision> {
        // Onboarding owns the pane before the editor exists, so its panels answer the exit keys
        // themselves.
        if kb.matches(key, "app.clear") || kb.matches(key, "app.exit") {
            return Some(OnboardingDecision::Exit);
        }
        self.panel.as_mut()?.handle_key(key, kb, osc_sink)
    }

    // @fork-change: remove-mandatory-login | ADD | symbols=OnboardingScreen::handle_mouse | why=Map block-relative mouse reports onto the provider and model picker rows | ref=cbac26f88
    /// One mouse report over the block: a left press or wheel turn on the mounted picker. The
    /// report's row is block-relative, so it maps into the picker's own rows first.
    pub(crate) fn handle_mouse(
        &mut self,
        event: &crate::mouse::MouseEvent,
    ) -> Option<OnboardingDecision> {
        let Some(OnboardingPanel::Providers(picker)) = self.panel.as_mut() else {
            return None;
        };
        if let Some(delta) = crate::mouse::wheel_scroll_delta(event) {
            picker.handle_wheel(delta);
            return None;
        }
        if event.button != crate::mouse::BUTTON_LEFT || !event.press || event.motion {
            return None;
        }
        let row = usize::from(event.y).checked_sub(1 + self.panel_top)?;
        picker.handle_mouse_click(row).map(OnboardingDecision::Pick)
    }

    /// One paste payload: the login dialog's field or the picker's search.
    pub fn handle_paste(&mut self, text: &str) {
        if let Some(panel) = self.panel.as_mut() {
            panel.handle_paste(text);
        }
    }

    /// Fold one auth-panel request into the mounted login dialog: render requests mount into the
    /// panel; a request with no mounted dialog cancels its flow.
    pub fn apply_auth_request(&mut self, request: crate::auth_panel::AuthPanelRequest) {
        use crate::auth_panel::AuthPanelRequest;
        match request {
            // The guarded arm: step chatter never renders on this surface ("onboarding narrates
            // itself"), while a direct showProgress line (the browser-sign-in fallback) does.
            AuthPanelRequest::Progress { message, chatter } => {
                let Some(OnboardingPanel::Auth { panel, .. }) = self.panel.as_mut() else {
                    return;
                };
                if !chatter {
                    panel.push_progress(&message);
                }
            }

            AuthPanelRequest::Waiting { message } => {
                let Some(OnboardingPanel::Auth { panel, .. }) = self.panel.as_mut() else {
                    return;
                };
                panel.push_waiting(&message);
            }
            AuthPanelRequest::AuthUrl { url, instructions } => {
                let Some(OnboardingPanel::Auth { panel, .. }) = self.panel.as_mut() else {
                    return;
                };
                panel.show_auth_url(url, instructions);
            }
            AuthPanelRequest::PastePrompt {
                prompt,
                tone,
                style,
                allow_empty,
                reply,
            } => {
                let Some(OnboardingPanel::Auth { panel, .. }) = self.panel.as_mut() else {
                    return;
                };
                panel.mount_paste(&prompt, tone, style, allow_empty, reply);
            }
            // The team selection is a question in the onboarding selection language (no heading —
            // the brand line returns), not the `/login` surface's team picker.
            AuthPanelRequest::SelectTeam {
                teams,
                current,
                reply,
            } => {
                let seed = teams
                    .iter()
                    .position(|team| Some(team.team_id.as_str()) == current.as_deref())
                    .map_or(0, |position| position + 1);
                self.mount_panel(OnboardingPanel::TeamQuestion {
                    choice: OnboardingChoice::new(
                        team_question_options(&teams),
                        Some(seed),
                        team_question_config(),
                    ),
                    teams,
                    reply: Some(reply),
                });
            }
            AuthPanelRequest::ProviderSettled { .. }
            | AuthPanelRequest::McpSettled { .. }
            | AuthPanelRequest::TracesSettled { .. } => {}
        }
    }

    // @fork-change: remove-mandatory-login | MODIFY | symbols=OnboardingScreen::render | why=Render welcome paragraphs, flow warnings, and the picker key-hint tray | ref=cbac26f88
    /// The full pane frame; the keybindings manager feeds the mounted panel's hint row.
    pub(crate) fn render(
        &mut self,
        theme: &Theme,
        width: usize,
        height: usize,
        kb: &crate::keybindings::KeybindingsManager,
    ) -> Vec<Line> {
        let width = width.max(1);
        let auth_panel_open = matches!(self.panel.as_ref(), Some(OnboardingPanel::Auth { .. }));
        let mut lines: Vec<Line> = vec![Vec::new()];
        lines.extend(self.mark_rows(theme, width));
        lines.push(Vec::new());
        lines.push(self.heading_line(theme));
        // The welcome paragraphs ride above a mounted Providers picker on the welcome screen;
        // other panels mount directly under the heading.
        match self.panel.as_mut() {
            None => lines.push(Vec::new()),
            Some(panel) => {
                if self.show_welcome_rows {
                    lines.extend(welcome_rows(theme, width));
                }
                if let Some(notice) = &self.notice {
                    for (index, text) in wrap_words(notice, width.saturating_sub(3).max(1))
                        .iter()
                        .enumerate()
                    {
                        let prefix = if index == 0 { " \u{26a0} " } else { "   " };
                        lines.push(vec![
                            Span::raw(prefix.to_string()),
                            theme.fg_span(ThemeColor::Warning, text),
                        ]);
                    }
                    lines.push(Vec::new());
                }
                self.panel_top = lines.len();
                lines.extend(panel.render(theme, width, kb));
            }
        }
        // A long sign-in link can wrap through the splash's fixed logo rows. Yield the logo
        // first so the full auth block fits whenever the pane can hold it. On a shorter terminal,
        // keep the block's final input and action rows visible like the session dock does.
        if auth_panel_open && lines.len() > height {
            lines.drain(..(LOGO_LINES.len() + 2));
            if lines.len() > height {
                lines.drain(..lines.len() - height);
            }
        }
        if let Some(OnboardingPanel::Providers(picker)) = self.panel.as_ref() {
            let chrome = crate::chrome::ChromeState {
                tray_override: Some(picker.hint_text(kb)),
                ..Default::default()
            };
            let tray = crate::chrome::render_tray(&chrome, theme, width);
            lines.truncate(height.saturating_sub(1));
            lines.push(tray);
        }
        while lines.len() < height {
            lines.push(Vec::new());
        }
        lines.truncate(height);
        lines
    }

    /// The block's heading: the mounted panel that names itself replaces the brand line.
    fn heading_line(&self, theme: &Theme) -> Line {
        let heading = self.panel.as_ref().and_then(|panel| panel.heading());
        if let Some(heading) = heading {
            let mut row: Line = vec![Span::styled(" ".to_string(), Style::default())];
            row.push(Span::styled(
                heading.to_string(),
                theme
                    .fg_style(ThemeColor::Text)
                    .add_modifier(Modifier::BOLD),
            ));
            return row;
        }
        Self::brand_line(theme)
    }

    fn brand_line(theme: &Theme) -> Line {
        let text = theme.fg_style(ThemeColor::Text);
        let mut row: Line = vec![Span::styled(" ".to_string(), Style::default())];
        row.push(Span::styled("Welcome to ".to_string(), text));
        row.push(Span::styled(
            "PRIME".to_string(),
            text.add_modifier(Modifier::BOLD),
        ));
        row.push(Span::styled(
            " Agent".to_string(),
            text.add_modifier(Modifier::ITALIC),
        ));
        row
    }

    fn mark_rows(&self, theme: &Theme, width: usize) -> Vec<Line> {
        let rows = LOGO_LINES.len();
        let mut canvas = vec![vec![cell(' ', ThemeColor::Dim, 0); width]; rows];
        // The mark keeps a quiet zone on the field: ambient dots and contours still drift across
        // the full width, scan columns only trail to the right of the zone.
        let quiet = (LOGO_INDENT, LOGO_INDENT + LOGO_WIDTH - 1, 0, rows - 1);
        self.draw_field(&mut canvas, width, rows, quiet);
        for (y, line) in LOGO_LINES.iter().enumerate() {
            for (x, character) in line.chars().enumerate() {
                if character != ' ' {
                    put(
                        &mut canvas,
                        LOGO_INDENT + x,
                        y,
                        character,
                        ThemeColor::Text,
                        8,
                    );
                }
            }
        }
        canvas
            .into_iter()
            .map(|row| render_cells(theme, row))
            .collect()
    }

    /// The lab field of the old full-screen splash, scaled to the mark's band: drifting ambient
    /// dots, a contour wave, a horizon of dashes, scan columns, and three particle traces.
    fn draw_field(
        &self,
        canvas: &mut [Vec<SplashCell>],
        width: usize,
        height: usize,
        quiet: (usize, usize, usize, usize),
    ) {
        let frame = self.frame;
        for y in 0..height {
            for x in 0..width {
                let hash = (x * 37 + y * 53 + (frame as usize) * 11 + x * y * 3) % 101;
                if hash < 3 {
                    put(canvas, x, y, '·', ThemeColor::Dim, 1);
                }
                let center_x = width * 36 / 100;
                let center_y = height * 54 / 100;
                let contour = (x as i64 - center_x as i64).abs()
                    + (y as i64 - center_y as i64).abs() * 4
                    + (x / 6) as i64
                    - frame as i64;
                if x < width * 82 / 100 && contour.rem_euclid(24) == 12 {
                    let character = if (x + y) % 5 == 0 { '╌' } else { '·' };
                    put(canvas, x, y, character, ThemeColor::BorderMuted, 2);
                }
                let horizon_y = height * 58 / 100;
                if y == horizon_y && x % 2 == 0 && (x + frame as usize) % 13 < 2 {
                    let tone = if (x + frame as usize).is_multiple_of(3) {
                        ThemeColor::Accent
                    } else {
                        ThemeColor::Dim
                    };
                    put(canvas, x, y, '─', tone, 3);
                }
                if x >= quiet.0 && !inside_quiet(x, y, quiet) && x % 4 == 0 {
                    let scan_index = x / 4;
                    let segment = (y + scan_index * 2 + (frame as usize / 2)) % 6;
                    if y > 0 && y < height - 1 && segment < 2 {
                        let character = if (scan_index + y) % 4 == 0 {
                            '┃'
                        } else {
                            '▎'
                        };
                        put(canvas, x, y, character, ThemeColor::MdLink, 4);
                    }
                }
            }
        }
        for trace_index in 0..3usize {
            let base = match trace_index {
                0 => height * 30 / 100,
                1 => height * 49 / 100,
                _ => height * 72 / 100,
            };
            for x in 0..width {
                let mut wave = (x * 2 + frame as usize + trace_index * 7) % 16;
                if wave > 7 {
                    wave = 15 - wave;
                }
                // `Math.trunc((wave - 3) / 2)`: negative waves pull the trace one
                // row up, so keep the signed division.
                let trace_y = (base as i64 + (wave as i64 - 3) / 2).max(0) as usize;
                if (x + frame as usize + trace_index * 13).is_multiple_of(41) {
                    put(canvas, x, trace_y, '◆', ThemeColor::Warning, 6);
                } else if (x + frame as usize).is_multiple_of(12) {
                    put(canvas, x, trace_y, '•', ThemeColor::Accent, 6);
                } else {
                    put(canvas, x, trace_y, '·', ThemeColor::Accent, 3);
                }
            }
        }
    }
}

/// Overwrite one cell when the new priority is at least the current one.
fn put(
    canvas: &mut [Vec<SplashCell>],
    x: usize,
    y: usize,
    character: char,
    tone: ThemeColor,
    priority: u8,
) {
    if y >= canvas.len() || x >= canvas[y].len() {
        return;
    }
    if canvas[y][x].priority > priority {
        return;
    }
    canvas[y][x] = cell(character, tone, priority);
}

fn inside_quiet(x: usize, y: usize, zone: (usize, usize, usize, usize)) -> bool {
    x >= zone.0 && x <= zone.1 && y >= zone.2 && y <= zone.3
}

fn render_cells(theme: &Theme, cells: Vec<SplashCell>) -> Line {
    let mut row: Line = Vec::new();
    let mut current: Option<ThemeColor> = None;
    let mut segment = String::new();
    for cell in cells {
        if current != Some(cell.tone) {
            if let Some(tone) = current.replace(cell.tone) {
                if !segment.is_empty() {
                    row.push(Span::styled(
                        std::mem::take(&mut segment),
                        theme.fg_style(tone),
                    ));
                }
            }
        }
        segment.push(cell.character);
    }
    if !segment.is_empty() {
        let tone = current.unwrap_or(ThemeColor::Dim);
        row.push(Span::styled(segment, theme.fg_style(tone)));
    }
    row
}

/// The selected-row wash: the canvas lifted a few percent toward the text colour — the theme
/// record's `background`, else the hardcoded dark/light canvas by the text luma.
pub(crate) fn highlight_wash(theme: &Theme) -> Color {
    let text = theme.fg_style(ThemeColor::Text).fg;
    // `onDark = !text || isLightColor(text)` — empty or light text both mean
    // light text over a dark canvas.
    let on_dark = match text {
        Some(Color::Rgb(r, g, b)) => {
            0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b) > 128.0
        }
        None | Some(Color::Reset | _) => true,
    };
    let lift = if on_dark {
        (255u16, 255, 255)
    } else {
        (0u16, 0, 0)
    };
    // `canvas = parseHexColor(colors.background) ?? (onDark ? DARK_CANVAS : LIGHT_CANVAS)`.
    let canvas = theme.background_rgb().map_or(
        if on_dark {
            (16u16, 16, 16)
        } else {
            (255u16, 255, 255)
        },
        |(r, g, b)| (u16::from(r), u16::from(g), u16::from(b)),
    );
    let blend = |lift: u16, canvas: u16| -> u8 {
        let value = f64::from(lift) * HIGHLIGHT_LIFT + f64::from(canvas) * (1.0 - HIGHLIGHT_LIFT);
        value.round().clamp(0.0, 255.0) as u8
    };
    let washed = (
        blend(lift.0, canvas.0),
        blend(lift.1, canvas.1),
        blend(lift.2, canvas.2),
    );
    match theme.mode {
        crate::theme::ColorMode::Color256 => Color::Indexed(crate::theme::rgb_to_256(washed)),
        crate::theme::ColorMode::TrueColor => Color::Rgb(washed.0, washed.1, washed.2),
    }
}

/// Greedy word wrap at `width` columns.
pub(crate) fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut row = String::new();
    for word in text.split(' ') {
        if row.is_empty() {
            row = word.to_string();
        } else if row.chars().count() + 1 + word.chars().count() <= width {
            row.push(' ');
            row.push_str(word);
        } else {
            rows.push(std::mem::take(&mut row));
            row = word.to_string();
        }
        while row.chars().count() > width {
            let cut: String = row.chars().take(width).collect();
            rows.push(cut);
            row = row.chars().skip(width).collect();
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

#[cfg(test)]
mod tests {
    // @fork-change: remove-mandatory-login | ADD | symbols=PRIME_LOGIN_HEADING | why=Keep the auth panel heading fixture local to tests after removing the product constant | ref=cbac26f88
    const PRIME_LOGIN_HEADING: &str = "Login with Prime Intellect";

    fn kb() -> crate::keybindings::KeybindingsManager {
        crate::keybindings::KeybindingsManager::new()
    }

    use super::*;
    use crate::theme::{ColorMode, Theme, ThemeJson};

    fn custom_theme(json: &str, mode: ColorMode) -> Theme {
        let json: ThemeJson = serde_json::from_str(json).expect("valid theme json");
        Theme::from_json(&json, mode)
    }

    /// The trace-question pane at 80x24, byte-identical to the pre-PR-C render: the golden was
    /// captured from the base commit's `OnboardingScreen::render` Debug output in the CI VM, so the
    /// parameterized choice panel must not move a single styled cell.
    #[test]
    fn trace_question_render_is_unchanged() {
        const GOLDEN: &str = r#"[[], [Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "·   " }, Span { style: Style::new().fg(Color::Rgb(82, 82, 91)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "                 " }, Span { style: Style::new().fg(Color::Reset), content: "▗▄▄█▀" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "              ·   " }, Span { style: Style::new().fg(Color::Rgb(82, 82, 91)), content: "╌" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "                         ·        " }], [Span { style: Style::new().fg(Color::Rgb(245, 158, 11)), content: "◆" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "      " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Reset), content: "███▄" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Reset), content: "▗▄███▀" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(82, 82, 91)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "· " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "      " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "      " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "┃" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "      " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "    · " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }], [Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "···" }, Span { style: Style::new().fg(Color::Reset), content: "▗█▛▐█▙" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Reset), content: "▗▄█▀▗█▀" }, Span { style: Style::new().fg(Color::Rgb(82, 82, 91)), content: "╌·" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(245, 158, 11)), content: "◆" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(82, 82, 91)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "•··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(245, 158, 11)), content: "◆" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "···" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "┃" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "•··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(245, 158, 11)), content: "◆" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "···" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }], [Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Reset), content: "▗█▛" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Reset), content: "▟██▙▄██▛" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Reset), content: "▟▛" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(82, 82, 91)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "┃" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }], [Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "•·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Reset), content: "▗▟▌" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Reset), content: "▐███▛▘▗▄█▖" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·•·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "─ " }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "···" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·•·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(245, 158, 11)), content: "◆" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "┃" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·─" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·•·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "· " }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "─·" }], [Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Reset), content: "▟███▄" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Reset), content: "▄▄▟███▀" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "┃" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "▎" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "··" }, Span { style: Style::new().fg(Color::Rgb(56, 189, 248)), content: "┃" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }], [Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "    " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Reset), content: "▜█▛▀▘" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "  " }, Span { style: Style::new().fg(Color::Reset), content: "▜█▛▀▘" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "     " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "     " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "   · " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(82, 82, 91)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "     " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "     " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "•" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " ·   " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "     " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }, Span { style: Style::new().fg(Color::Rgb(124, 111, 175)), content: "·" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " " }], [], [Span { style: Style::new(), content: " " }, Span { style: Style::new().fg(Color::Reset), content: "Welcome to " }, Span { style: Style::new().fg(Color::Reset).bold(), content: "PRIME" }, Span { style: Style::new().fg(Color::Reset).italic(), content: " Agent" }], [], [Span { style: Style::new().fg(Color::Reset), content: " Share agent traces with Prime Intellect?" }], [], [Span { style: Style::new().fg(Color::Rgb(161, 161, 170)), content: " Trace sharing helps us train better open-source" }], [Span { style: Style::new().fg(Color::Rgb(161, 161, 170)), content: " models and improve the open agent ecosystem for" }], [Span { style: Style::new().fg(Color::Rgb(161, 161, 170)), content: " everyone." }], [], [Span { style: Style::new(), content: " " }, Span { style: Style::new().fg(Color::Reset).bg(Color::Rgb(35, 35, 35)).bold(), content: "> Share" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)).bg(Color::Rgb(35, 35, 35)), content: "                       " }], [Span { style: Style::new(), content: " " }, Span { style: Style::new().fg(Color::Rgb(161, 161, 170)), content: "  Not now" }, Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: "                     " }], [], [Span { style: Style::new().fg(Color::Rgb(113, 113, 122)), content: " You can change this anytime with /traces." }], [], [], []]"#;
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        let kb = crate::keybindings::KeybindingsManager::new();
        let lines = OnboardingScreen::new().render(&theme, 80, 24, &kb);
        assert_eq!(format!("{lines:?}"), GOLDEN);
    }

    #[test]
    fn wash_blends_against_the_theme_background() {
        let theme = custom_theme(
            r##"{ "name": "custom", "colors": { "text": "#f4f4f5", "background": "#050506" } }"##,
            ColorMode::TrueColor,
        );
        // Light text lifts white over the canvas (TS `HIGHLIGHT_LIFT` 0.08):
        // blend(255, 5) = 25, blend(255, 6) = 26.
        assert_eq!(highlight_wash(&theme), Color::Rgb(25, 25, 26));
        let theme = custom_theme(
            r##"{ "name": "custom", "colors": { "text": "#f4f4f5", "background": "#050506" } }"##,
            ColorMode::Color256,
        );
        // The 256-color mode quantizes the washed colour, not the canvas.
        assert_eq!(
            highlight_wash(&theme),
            Color::Indexed(crate::theme::rgb_to_256((25, 25, 26)))
        );

        let theme = custom_theme(
            r##"{ "name": "custom", "colors": { "text": "#000000", "background": "#f0f0f0" } }"##,
            ColorMode::TrueColor,
        );
        // Dark text lifts black over the light canvas: blend(0, 240) = 221.
        assert_eq!(highlight_wash(&theme), Color::Rgb(221, 221, 221));
    }

    #[test]
    fn wash_falls_back_to_the_hardcoded_canvas() {
        // The built-in themes carry no background key: dark canvas (16,16,16)
        // lifted toward white — blend(255, 16) = 35.
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        assert_eq!(highlight_wash(&theme), Color::Rgb(35, 35, 35));
        let theme = Theme::builtin("prime", ColorMode::Color256);
        assert_eq!(
            highlight_wash(&theme),
            Color::Indexed(crate::theme::rgb_to_256((35, 35, 35)))
        );
        // A 3-hex background is not the TS `parseHexColor` shape: fallback.
        let theme = custom_theme(
            r##"{ "name": "custom", "colors": { "text": "#f4f4f5", "background": "#abc" } }"##,
            ColorMode::TrueColor,
        );
        assert_eq!(highlight_wash(&theme), Color::Rgb(35, 35, 35));
        // Dark text without a background washes over the light canvas:
        // blend(0, 255) = 235.
        let theme = custom_theme(
            r##"{ "name": "custom", "colors": { "text": "#000000" } }"##,
            ColorMode::TrueColor,
        );
        assert_eq!(highlight_wash(&theme), Color::Rgb(235, 235, 235));
    }

    // @fork-change: remove-mandatory-login | ADD | symbols=a_click_on_a_provider_row_selects_it_inside_the_block,the_welcome_block_ends_with_the_key_hint_tray,a_notice_renders_above_the_welcome_picker | why=Cover mouse selection, key-hint tray, and flow warnings on the welcome picker | ref=cbac26f88
    /// A left click on a provider row inside the rendered block selects it, and Enter then answers
    /// that provider; the row offset comes from the block's own layout, not a fixed line.
    #[test]
    fn a_click_on_a_provider_row_selects_it_inside_the_block() {
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        let options = (0..3)
            .map(|i| crate::onboarding_flow::ProviderPickerOption {
                id: format!("provider-{i}"),
                name: format!("Provider {i}"),
                connected: false,
                available: true,
            })
            .collect();
        let mut screen = OnboardingScreen::welcome(options);
        let rows = screen.render(&theme, 80, 40, &kb());
        let row = rows
            .iter()
            .position(|line| {
                line.iter()
                    .map(|span| span.content.as_str())
                    .collect::<String>()
                    .contains("Provider 1")
            })
            .expect("provider 1 is rendered");
        let click = crate::mouse::MouseEvent {
            button: crate::mouse::BUTTON_LEFT,
            x: 10,
            y: u16::try_from(row + 1).expect("row fits"),
            press: true,
            motion: false,
            shift: false,
            alt: false,
            ctrl: false,
        };
        assert!(
            screen.handle_mouse(&click).is_none(),
            "a first click selects without confirming"
        );
        let mut sink = crate::clipboard::OscSink::Buffer(Vec::new());
        let decision = screen.handle_key(&crate::keys::KeyId::from("enter"), &kb(), &mut sink);
        assert!(
            matches!(
                decision,
                Some(OnboardingDecision::Pick(
                    crate::onboarding_flow::ProviderPick::Provider(ref id)
                )) if id == "provider-1"
            ),
            "Enter answers the clicked provider"
        );
    }

    /// The welcome block closes with the tray-style hint row built from the bound keys.
    #[test]
    fn the_welcome_block_ends_with_the_key_hint_tray() {
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        let mut screen = OnboardingScreen::welcome(Vec::new());
        let rows = screen.render(&theme, 100, 40, &kb());
        let last: String = rows
            .iter()
            .rev()
            .find(|line| !line.is_empty())
            .expect("the tray row renders")
            .iter()
            .map(|span| span.content.as_str())
            .collect();
        assert!(
            last.contains("Enter/\u{2192} select"),
            "the hint names confirm: {last:?}"
        );
        assert!(
            last.contains("Esc/\u{2190} later"),
            "the hint names the later exit: {last:?}"
        );
    }

    /// A flow warning renders above the mounted picker and keeps the click rows aligned below it.
    #[test]
    fn a_notice_renders_above_the_welcome_picker() {
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        let mut screen = OnboardingScreen::welcome(Vec::new())
            .with_notice("The model list could not be loaded".to_string());
        let rows = screen.render(&theme, 80, 40, &kb());
        let warning_row = rows
            .iter()
            .position(|line| {
                line.iter()
                    .map(|span| span.content.as_str())
                    .collect::<String>()
                    .contains("The model list could not be loaded")
            })
            .expect("the warning row renders");
        let continue_row = rows
            .iter()
            .position(|line| {
                line.iter()
                    .map(|span| span.content.as_str())
                    .collect::<String>()
                    .contains("Continue without signing in")
            })
            .expect("the welcome picker renders");
        assert!(
            warning_row < continue_row,
            "the warning sits above the picker"
        );
    }

    /// The guarded arm: `onProgress` step chatter never renders on the onboarding block, the
    /// browser-fallback's direct line does.
    // @fork-change: remove-mandatory-login | MODIFY | symbols=the_onboarding_fold_drops_step_chatter_keeps_direct_lines | why=Build the screen from the provider-first welcome fixture | ref=cbac26f88
    #[test]
    fn the_onboarding_fold_drops_step_chatter_keeps_direct_lines() {
        let mut screen = OnboardingScreen::welcome(Vec::new());
        screen.mount_panel(crate::onboarding_flow::OnboardingPanel::Auth {
            panel: std::boxed::Box::new(crate::auth_panel::AuthPanel::onboarding(
                "Login to Prime Inference",
            )),
            heading: Some(PRIME_LOGIN_HEADING.to_string()),
        });
        screen.apply_auth_request(crate::auth_panel::AuthPanelRequest::Progress {
            message: "Generating the browser challenge...".to_string(),
            chatter: true,
        });
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        let rows = screen.render(&theme, 80, 24, &kb());
        let text = rows
            .iter()
            .map(|line| {
                line.iter()
                    .map(|span| span.content.clone())
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        assert!(
            !text
                .iter()
                .any(|row| row.contains("Generating the browser challenge")),
            "the step chatter stays out of the onboarding block: {text:?}"
        );
        assert!(
            !text
                .iter()
                .any(|row| row.contains("Preparing authentication")),
            "no progress block opened: {text:?}"
        );
        screen.apply_auth_request(crate::auth_panel::AuthPanelRequest::Progress {
            message: "Browser sign-in unavailable (mock).".to_string(),
            chatter: false,
        });
        let rows = screen.render(&theme, 80, 24, &kb());
        let text = rows
            .iter()
            .map(|line| {
                line.iter()
                    .map(|span| span.content.clone())
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        assert!(
            text.iter()
                .any(|row| row.contains("Browser sign-in unavailable (mock).")),
            "the direct fallback line renders: {text:?}"
        );
    }

    /// `showWaiting` carries no onboarding guard, so the waiting line renders here too — below the
    /// browser URL block.
    // @fork-change: remove-mandatory-login | MODIFY | symbols=the_onboarding_fold_renders_the_device_flow_waiting_line | why=Build the screen from the provider-first welcome fixture | ref=cbac26f88
    #[test]
    fn the_onboarding_fold_renders_the_device_flow_waiting_line() {
        let mut screen = OnboardingScreen::welcome(Vec::new());
        screen.mount_panel(crate::onboarding_flow::OnboardingPanel::Auth {
            panel: std::boxed::Box::new(crate::auth_panel::AuthPanel::onboarding(
                "Login to GitHub Copilot",
            )),
            heading: Some(PRIME_LOGIN_HEADING.to_string()),
        });
        screen.apply_auth_request(crate::auth_panel::AuthPanelRequest::AuthUrl {
            url: "https://fixture.example/device".to_string(),
            instructions: None,
        });
        screen.apply_auth_request(crate::auth_panel::AuthPanelRequest::Waiting {
            message: "Waiting for browser authentication...".to_string(),
        });
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        let rows = screen.render(&theme, 80, 24, &kb());
        let text = rows
            .iter()
            .map(|line| {
                line.iter()
                    .map(|span| span.content.clone())
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        let url = text
            .iter()
            .position(|row| row.contains("fixture.example/device"))
            .expect("the url row");
        let waiting = text
            .iter()
            .position(|row| row.contains("Waiting for browser authentication"))
            .expect("the waiting row");
        assert!(
            waiting > url,
            "the waiting line rides below the URL block: {text:?}"
        );
    }

    /// When the link wraps, the decorative mark yields its rows to the complete link and the
    /// action row. A 24-row terminal has room for both once the mark is omitted.
    // @fork-change: remove-mandatory-login | MODIFY | symbols=wrapped_onboarding_auth_url_keeps_the_link_and_actions_visible | why=Build the screen from the provider-first welcome fixture | ref=cbac26f88
    #[test]
    fn wrapped_onboarding_auth_url_keeps_the_link_and_actions_visible() {
        let mut screen = OnboardingScreen::welcome(Vec::new());
        screen.mount_panel(crate::onboarding_flow::OnboardingPanel::Auth {
            panel: std::boxed::Box::new(crate::auth_panel::AuthPanel::onboarding(
                "Login to Prime Inference",
            )),
            heading: Some(PRIME_LOGIN_HEADING.to_string()),
        });
        let url = format!("https://example.test/oauth?state={}", "a".repeat(450));
        screen.apply_auth_request(crate::auth_panel::AuthPanelRequest::AuthUrl {
            url: url.clone(),
            instructions: None,
        });
        screen.apply_auth_request(crate::auth_panel::AuthPanelRequest::PastePrompt {
            prompt: "Redirect URL:".to_string(),
            tone: crate::auth_panel::PastePromptTone::Text,
            style: crate::auth_panel::PasteStyle::Visible,
            allow_empty: false,
            reply: tokio::sync::oneshot::channel().0,
        });
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        let rows = screen.render(&theme, 40, 24, &kb());
        let text: Vec<String> = rows
            .iter()
            .map(|row| {
                let raw = row
                    .iter()
                    .map(|span| span.content.as_str())
                    .collect::<String>();
                crate::hyperlinks::strip_osc8_content(&raw)
            })
            .collect();
        let joined = text.iter().map(|row| row.trim()).collect::<String>();
        assert!(
            joined.contains(&url),
            "the complete URL remains visible: {text:?}"
        );
        assert!(
            joined.contains("Redirect URL:"),
            "the paste prompt remains visible: {text:?}"
        );
        assert!(
            joined.contains("Paste value"),
            "the paste field remains visible: {text:?}"
        );
        assert!(
            joined.contains("copy") && joined.contains("cancel"),
            "the URL actions remain visible: {text:?}"
        );
    }

    /// The `SelectTeam` request mounts the onboarding choice question (the brand line returns — no
    /// heading) with the personal account first and the teams' slugs as identifiers.
    // @fork-change: remove-mandatory-login | MODIFY | symbols=the_team_selection_mounts_the_onboarding_choice_question | why=Build the screen from the provider-first welcome fixture and local heading fixture | ref=cbac26f88
    #[test]
    fn the_team_selection_mounts_the_onboarding_choice_question() {
        use crate::auth_panel::{AuthPanelRequest, PrimeTeamOption, PrimeTeamPick};
        let mut screen = OnboardingScreen::welcome(Vec::new());
        screen.mount_panel(crate::onboarding_flow::OnboardingPanel::Auth {
            panel: std::boxed::Box::new(crate::auth_panel::AuthPanel::onboarding(
                "Login to Prime Inference",
            )),
            heading: Some(PRIME_LOGIN_HEADING.to_string()),
        });
        let (reply, answer) = tokio::sync::oneshot::channel();
        screen.apply_auth_request(AuthPanelRequest::SelectTeam {
            teams: vec![
                PrimeTeamOption {
                    team_id: "team-acme".to_string(),
                    name: "Acme Corp".to_string(),
                    slug: Some("acme".to_string()),
                    role: Some("Owner".to_string()),
                    created_at: None,
                },
                PrimeTeamOption {
                    team_id: "team-beta".to_string(),
                    name: "Beta Team".to_string(),
                    slug: None,
                    role: None,
                    created_at: None,
                },
            ],
            current: Some("team-beta".to_string()),
            reply,
        });
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        let rows = screen.render(&theme, 80, 24, &kb());
        let text = rows
            .iter()
            .map(|line| {
                line.iter()
                    .map(|span| span.content.clone())
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        // The heading reverted to the brand line.
        assert!(
            text.iter().any(|row| row.contains("Welcome to ")),
            "the brand line returns over the team question: {text:?}"
        );
        assert!(
            !text
                .iter()
                .any(|row| row.contains("Login with Prime Intellect")),
            "no login heading rides the question: {text:?}"
        );
        assert!(
            text.iter().any(|row| row.contains(TEAM_QUESTION_PROMPT)),
            "the TS prompt: {text:?}"
        );
        let seed = text
            .iter()
            .find(|row| row.contains("> Beta Team"))
            .expect("the stored team is seeded");
        assert!(
            seed.starts_with(" > Beta Team"),
            "the seeded row renders in the selection language: {seed:?}"
        );
        assert!(
            text.iter().any(|row| row.contains("  Personal account")),
            "the personal row rides first: {text:?}"
        );
        assert!(
            text.iter().any(|row| row.contains("@acme")),
            "the team slug renders as the dim identifier: {text:?}"
        );
        let kb = crate::keybindings::KeybindingsManager::new();
        let mut sink = crate::clipboard::OscSink::Buffer(Vec::new());
        screen.handle_key(&crate::keys::KeyId::from("enter"), &kb, &mut sink);
        match answer.blocking_recv().expect("the pick answered") {
            PrimeTeamPick::Team(team) => assert_eq!(team.team_id, "team-beta"),
            other => panic!("the seeded team answered, got {other:?}"),
        }
    }

    /// The installer's banner (install-rust.sh's awk port of this splash)
    /// draws the same canvas as `mark_rows` — every character and tone —
    /// for the same frame and width, so the two cannot drift.
    #[test]
    #[cfg(unix)]
    fn the_installer_banner_matches_the_splash() {
        let script = include_str!("../../../install-rust.sh");
        let program = script
            .split("# BANNER_AWK_BEGIN\n")
            .nth(1)
            .and_then(|rest| rest.split("# BANNER_AWK_END").next())
            .expect("the installer carries the banner program");
        let theme = Theme::builtin("prime", ColorMode::TrueColor);
        let tone = |color: Option<Color>| match color {
            Some(Color::Rgb(113, 113, 122)) => 'D',
            Some(Color::Rgb(82, 82, 91)) => 'B',
            Some(Color::Rgb(124, 111, 175)) => 'A',
            Some(Color::Rgb(56, 189, 248)) => 'L',
            Some(Color::Rgb(245, 158, 11)) => 'W',
            Some(Color::Reset) | None => 'T',
            other => panic!("unexpected splash tone {other:?}"),
        };
        for (frame, width) in [(0_u64, 80_usize), (1, 80), (7, 40), (113, 61), (250, 119)] {
            let mut screen = OnboardingScreen::new();
            screen.frame = frame;
            let expected: Vec<String> = screen
                .mark_rows(&theme, width)
                .iter()
                .map(|row| {
                    let chars: String = row.iter().map(|span| span.content.as_str()).collect();
                    let tones: String = row
                        .iter()
                        .flat_map(|span| {
                            std::iter::repeat_n(tone(span.style.fg), span.content.chars().count())
                        })
                        .collect();
                    format!("{chars}\t{tones}")
                })
                .collect();
            let output = std::process::Command::new("awk")
                .args(["-v", "parity=1"])
                .args(["-v", &format!("frame={frame}")])
                .args(["-v", &format!("width={width}")])
                .arg(program)
                .output()
                .expect("run awk");
            assert!(output.status.success(), "awk failed: {output:?}");
            let actual: Vec<String> = String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::to_string)
                .collect();
            assert_eq!(actual, expected, "frame {frame} at width {width}");
        }
    }
}
