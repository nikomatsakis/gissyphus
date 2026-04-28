pub mod input;
pub mod markdown;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{cursor, execute};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use tokio::sync::mpsc;

use crate::acp::{ChatMessage, ScreenUpdate};
use input::{InputState, InputWidget};
use markdown::ActionLink;

/// Focus mode for the TUI.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Focus {
    Actions,
    Chat,
}

/// Main TUI application state.
pub struct App {
    /// Current markdown content from show_screen.
    screen_markdown: String,
    /// Current breadcrumbs.
    breadcrumbs: Vec<String>,
    /// Extracted action links from the markdown.
    action_links: Vec<ActionLink>,
    /// Currently selected action link index.
    selected_action: usize,
    /// Chat input state.
    input: InputState,
    /// Streaming chat text from the agent.
    chat_text: String,
    /// Whether the agent is currently thinking.
    thinking: bool,
    /// Current focus.
    focus: Focus,
    /// Fatal error from the ACP session.
    error: Option<String>,
    /// Whether the log panel is visible (toggled with F12).
    show_log: bool,
    /// Path to the log file.
    log_path: PathBuf,
    /// Cached tail of the log file, pre-wrapped to log panel width.
    log_lines: Vec<String>,
    /// Log scroll offset (0 = bottom/latest).
    log_scroll: u16,
    /// Log panel area for mouse hit testing.
    log_area: Option<ratatui::layout::Rect>,
    /// Width used for last pre-wrap (to detect resize).
    log_wrap_width: u16,
}

impl App {
    fn new(log_path: PathBuf) -> Self {
        Self {
            screen_markdown: String::new(),
            breadcrumbs: vec!["Welcome".to_string()],
            action_links: Vec::new(),
            selected_action: 0,
            input: InputState::new(),
            chat_text: String::new(),
            thinking: true,
            focus: Focus::Actions,
            error: None,
            show_log: false,
            log_path,
            log_lines: Vec::new(),
            log_scroll: 0,
            log_area: None,
            log_wrap_width: 0,
        }
    }

    fn apply_screen_update(&mut self, update: ScreenUpdate) {
        self.screen_markdown = update.markdown;
        self.breadcrumbs = if update.breadcrumbs.is_empty() {
            vec!["Gissyphus".to_string()]
        } else {
            update.breadcrumbs
        };
        self.action_links = markdown::extract_action_links(&self.screen_markdown);
        self.selected_action = 0;
        self.chat_text.clear();
        self.thinking = false;
        if !self.action_links.is_empty() {
            self.focus = Focus::Actions;
        }
    }
}

/// Run the TUI event loop on the main thread.
pub fn run(
    screen_rx: &mut mpsc::UnboundedReceiver<ScreenUpdate>,
    prompt_tx: &mpsc::UnboundedSender<String>,
    chat_rx: &mut mpsc::UnboundedReceiver<ChatMessage>,
    log_path: &Path,
) -> anyhow::Result<()> {
    // Setup terminal
    terminal::enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        cursor::Hide,
        crossterm::event::EnableMouseCapture
    )?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(log_path.to_path_buf());
    let result = run_loop(&mut terminal, &mut app, screen_rx, prompt_tx, chat_rx);

    // Restore terminal
    terminal::disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        cursor::Show,
        crossterm::event::DisableMouseCapture
    )?;

    result
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    screen_rx: &mut mpsc::UnboundedReceiver<ScreenUpdate>,
    prompt_tx: &mpsc::UnboundedSender<String>,
    chat_rx: &mut mpsc::UnboundedReceiver<ChatMessage>,
) -> anyhow::Result<()> {
    loop {
        // Drain channel updates
        while let Ok(update) = screen_rx.try_recv() {
            app.apply_screen_update(update);
        }
        while let Ok(msg) = chat_rx.try_recv() {
            match msg {
                ChatMessage::Text(text) => app.chat_text.push_str(&text),
                ChatMessage::TurnDone => app.thinking = false,
                ChatMessage::Error(err) => {
                    app.thinking = false;
                    app.error = Some(err);
                }
            }
        }

        // Refresh log if panel is open
        if app.show_log {
            let width = app
                .log_area
                .map(|a| a.width.saturating_sub(2) as usize) // account for border
                .unwrap_or(80)
                .max(10);
            let raw = tail_file(&app.log_path, 2000);
            let old_count = app.log_lines.len();
            app.log_lines = wrap_lines(&raw, width);
            app.log_wrap_width = width as u16;
            // Stay at bottom if we were there
            if app.log_scroll == 0 && app.log_lines.len() != old_count {
                // already at bottom
            }
        }

        // Draw
        terminal.draw(|frame| draw(frame, app))?;

        // Poll for input events (50ms timeout to keep responsive)
        if event::poll(Duration::from_millis(50))? {
            let ev = event::read()?;

            // Mouse scroll in log panel
            if let Event::Mouse(mouse) = &ev {
                if app.show_log {
                    if let Some(area) = app.log_area {
                        if mouse.column >= area.x
                            && mouse.column < area.x + area.width
                            && mouse.row >= area.y
                            && mouse.row < area.y + area.height
                        {
                            let max_scroll = app.log_lines.len().saturating_sub(1) as u16;
                            match mouse.kind {
                                crossterm::event::MouseEventKind::ScrollUp => {
                                    app.log_scroll = (app.log_scroll + 3).min(max_scroll);
                                }
                                crossterm::event::MouseEventKind::ScrollDown => {
                                    app.log_scroll = app.log_scroll.saturating_sub(3);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }

            if let Event::Key(key) = ev {
                // Only handle key press, not release or repeat
                if key.kind != crossterm::event::KeyEventKind::Press {
                    continue;
                }
                // Ctrl+C or q (when not in chat) to quit
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    return Ok(());
                }

                // F12 toggles log panel in any focus mode
                if key.code == KeyCode::F(12) {
                    app.show_log = !app.show_log;
                    app.log_scroll = 0;
                    continue;
                }

                // Log scroll keys when panel is open
                if app.show_log {
                    let max_scroll = app.log_lines.len().saturating_sub(1) as u16;
                    match key.code {
                        KeyCode::PageUp => {
                            app.log_scroll = (app.log_scroll + 20).min(max_scroll);
                            continue;
                        }
                        KeyCode::PageDown => {
                            app.log_scroll = app.log_scroll.saturating_sub(20);
                            continue;
                        }
                        KeyCode::Home => {
                            app.log_scroll = max_scroll;
                            continue;
                        }
                        KeyCode::End => {
                            app.log_scroll = 0;
                            continue;
                        }
                        _ => {}
                    }
                }

                match app.focus {
                    Focus::Actions => match key.code {
                        KeyCode::Tab => app.focus = Focus::Chat,
                        KeyCode::Up | KeyCode::Char('k') => {
                            if app.selected_action > 0 {
                                app.selected_action -= 1;
                            }
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            if app.selected_action + 1 < app.action_links.len() {
                                app.selected_action += 1;
                            }
                        }
                        KeyCode::Enter => {
                            if let Some(link) = app.action_links.get(app.selected_action) {
                                let msg = format!("<action-url>{}</action-url>", link.action);
                                let _ = prompt_tx.send(msg);
                                app.thinking = true;
                                app.chat_text.clear();
                            }
                        }
                        KeyCode::Char('q') => return Ok(()),
                        _ => {}
                    },
                    Focus::Chat => match key.code {
                        KeyCode::Tab => {
                            if !app.action_links.is_empty() {
                                app.focus = Focus::Actions;
                            }
                        }
                        KeyCode::Esc => {
                            if !app.action_links.is_empty() {
                                app.focus = Focus::Actions;
                            }
                        }
                        KeyCode::Enter => {
                            let text = app.input.take();
                            if !text.is_empty() {
                                let _ = prompt_tx.send(text);
                                app.thinking = true;
                                app.chat_text.clear();
                            }
                        }
                        KeyCode::Backspace => app.input.backspace(),
                        KeyCode::Delete => app.input.delete(),
                        KeyCode::Left => app.input.move_left(),
                        KeyCode::Right => app.input.move_right(),
                        KeyCode::Char(c) => app.input.insert(c),
                        _ => {}
                    },
                }
            }
        }
    }
}

fn draw(frame: &mut ratatui::Frame, app: &mut App) {
    // If log panel is open, split vertically: main area on top, log on bottom
    let (main_area, log_area) = if app.show_log {
        let v_chunks = Layout::vertical([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(frame.area());
        app.log_area = Some(v_chunks[1]);
        (v_chunks[0], Some(v_chunks[1]))
    } else {
        app.log_area = None;
        (frame.area(), None)
    };

    let chunks = Layout::vertical([
        Constraint::Length(1), // breadcrumbs
        Constraint::Min(3),    // content
        Constraint::Length(3), // chat input
    ])
    .split(main_area);

    // Breadcrumbs bar
    let mut crumbs: Vec<Span> = app
        .breadcrumbs
        .iter()
        .enumerate()
        .flat_map(|(i, crumb)| {
            let mut spans = Vec::new();
            if i > 0 {
                spans.push(Span::styled(" > ", Style::default().fg(Color::DarkGray)));
            }
            spans.push(Span::styled(
                crumb.clone(),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ));
            spans
        })
        .collect();
    // Right-align F12 hint
    crumbs.push(Span::styled(
        "  [F12: log]",
        Style::default().fg(Color::DarkGray),
    ));
    let breadcrumb_line = Paragraph::new(Line::from(crumbs))
        .style(Style::default().bg(Color::DarkGray).fg(Color::White));
    frame.render_widget(breadcrumb_line, chunks[0]);

    // Content area: markdown + action links + chat text
    let content_block = Block::default().borders(Borders::NONE);
    let inner = content_block.inner(chunks[1]);
    frame.render_widget(content_block, chunks[1]);

    // Split content area: markdown on top, action links, then chat text at bottom
    let mut content_lines: Vec<Line> = Vec::new();

    // Render markdown via tui-markdown
    if !app.screen_markdown.is_empty() {
        let md_text = tui_markdown::from_str(&app.screen_markdown);
        content_lines.extend(md_text.lines);
    }

    // Render action links as selectable items
    if !app.action_links.is_empty() {
        content_lines.push(Line::from(""));
        for (i, link) in app.action_links.iter().enumerate() {
            let is_selected = app.focus == Focus::Actions && i == app.selected_action;
            let style = if is_selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(Color::Blue)
                    .add_modifier(Modifier::UNDERLINED)
            };
            let prefix = if is_selected { "▶ " } else { "  " };
            content_lines.push(Line::from(Span::styled(
                format!("{prefix}{}", link.label),
                style,
            )));
        }
    }

    // Show error if the session died
    if let Some(err) = &app.error {
        content_lines.push(Line::from(""));
        content_lines.push(Line::from(Span::styled(
            "❌ Agent error:",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )));
        for line in err.lines() {
            content_lines.push(Line::from(Span::styled(
                line.to_string(),
                Style::default().fg(Color::Red),
            )));
        }
        let log_path = dirs::cache_dir()
            .unwrap_or_default()
            .join("gissyphus")
            .join("gissyphus.log");
        content_lines.push(Line::from(""));
        content_lines.push(Line::from(Span::styled(
            format!("See log: {}", log_path.display()),
            Style::default().fg(Color::DarkGray),
        )));
    }

    // Show streaming chat text / thinking indicator
    if app.thinking && app.chat_text.is_empty() {
        content_lines.push(Line::from(""));
        content_lines.push(Line::from(Span::styled(
            "⏳ Thinking...",
            Style::default().fg(Color::Yellow),
        )));
    } else if !app.chat_text.is_empty() {
        content_lines.push(Line::from(""));
        content_lines.push(Line::from(Span::styled(
            "─── Agent ───",
            Style::default().fg(Color::DarkGray),
        )));
        for line in app.chat_text.lines() {
            content_lines.push(Line::from(Span::styled(
                line.to_string(),
                Style::default().fg(Color::Gray),
            )));
        }
    }

    let content = Paragraph::new(content_lines).wrap(Wrap { trim: false });
    frame.render_widget(content, inner);

    // Chat input
    let input_block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(if app.focus == Focus::Chat {
            " Chat (Enter to send, Tab for actions) "
        } else {
            " Tab to chat "
        });
    let input_inner = input_block.inner(chunks[2]);
    frame.render_widget(input_block, chunks[2]);

    let input_widget = InputWidget {
        state: &app.input,
        focused: app.focus == Focus::Chat,
    };
    frame.render_widget(input_widget, input_inner);

    // Set cursor position when chat is focused
    if app.focus == Focus::Chat {
        frame.set_cursor_position((input_inner.x + 2 + app.input.cursor as u16, input_inner.y));
    }

    // Log panel (bottom row)
    if let Some(log_area) = log_area {
        let scroll_info = if app.log_scroll > 0 {
            format!(" Log [↑{}] (PgUp/PgDn/Scroll, F12 close) ", app.log_scroll)
        } else {
            " Log (PgUp/PgDn/Scroll, F12 close) ".to_string()
        };
        let log_block = Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(Color::DarkGray))
            .title(scroll_info)
            .title_style(Style::default().fg(Color::Yellow));
        let log_inner = log_block.inner(log_area);
        frame.render_widget(log_block, log_area);

        let height = log_inner.height as usize;
        let total = app.log_lines.len();
        let end = total.saturating_sub(app.log_scroll as usize);
        let start = end.saturating_sub(height);
        let visible: Vec<Line> = app.log_lines[start..end]
            .iter()
            .map(|l| {
                Line::from(Span::styled(
                    l.as_str(),
                    Style::default().fg(Color::DarkGray),
                ))
            })
            .collect();

        // No wrap here — lines are already pre-wrapped
        let log_paragraph = Paragraph::new(visible);
        frame.render_widget(log_paragraph, log_inner);
    }
}

/// Read the last `n` lines from a file. Returns empty string on error.
fn tail_file(path: &Path, n: usize) -> String {
    let Ok(content) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

/// Pre-wrap raw log text into lines that fit within `width` columns.
fn wrap_lines(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.chars().count() <= width {
            out.push(line.to_string());
        } else {
            let mut buf = String::new();
            let mut col = 0;
            for ch in line.chars() {
                if col >= width {
                    out.push(std::mem::take(&mut buf));
                    col = 0;
                }
                buf.push(ch);
                col += 1;
            }
            if !buf.is_empty() {
                out.push(buf);
            }
        }
    }
    out
}
