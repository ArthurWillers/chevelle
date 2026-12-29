use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Gauge, List, ListItem, Paragraph, Wrap};
use ratatui_image::StatefulImage;

use crate::core::burner::BurnPhase;
use crate::core::splitter::format_mm_ss;
use crate::ui::app::{ActionButton, App, DiscBurnState, FocusPane, Modal, SPEED_OPTIONS, on_off};

// Readable dark palette — color is always paired with explicit text labels.
const BG_DARK: Color = Color::Rgb(16, 18, 24);
const BG_PANEL: Color = Color::Rgb(24, 28, 36);
const FG_PRIMARY: Color = Color::Rgb(235, 238, 245);
const FG_MUTED: Color = Color::Rgb(150, 160, 178);
const ACCENT: Color = Color::Rgb(92, 198, 255);
const OK_COLOR: Color = Color::Rgb(110, 220, 140);
const WARN_COLOR: Color = Color::Rgb(245, 195, 85);
const ERR_COLOR: Color = Color::Rgb(245, 105, 105);

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(BG_DARK)), area);

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // Header
            Constraint::Min(10),   // Main split
            Constraint::Length(3), // Action buttons
            Constraint::Length(1), // Status bar
        ])
        .split(area);

    draw_header(frame, app, root[0]);

    let main_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(34), Constraint::Percentage(66)])
        .split(root[1]);

    app.browser_rect = main_cols[0];
    draw_browser(frame, app, main_cols[0]);
    draw_workspace(frame, app, main_cols[1]);
    draw_action_bar(frame, app, root[2]);
    draw_status_bar(frame, app, root[3]);

    if let Some(modal) = app.modal.clone() {
        draw_modal(frame, app, &modal, area);
    }
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let drive_count = app.detected_drives.len();
    let drive_badge = if drive_count > 0 {
        format!(
            "{} ({drive_count} drive(s) detected)",
            app.prefs.burn_device
        )
    } else {
        format!("{} (no drive detected)", app.prefs.burn_device)
    };

    let line1 = Line::from(vec![
        Span::styled(
            " CHEVELLE ",
            Style::default()
                .fg(BG_DARK)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " Audio CD Mastering & Burning (DAO Gapless) ",
            Style::default().fg(FG_PRIMARY).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("| Drive: {drive_badge} | Speed: {}x", app.prefs.burn_speed),
            Style::default().fg(FG_MUTED),
        ),
    ]);

    let line2 = Line::from(vec![Span::styled(
        format!(
            " Norm: [{}]  CD-Text: [{}]  Verify: [{}]  Eject: [{}]  | Tab: switch pane",
            on_off(app.prefs.normalize_audio),
            on_off(app.prefs.cd_text),
            on_off(app.prefs.verify_after_burn),
            on_off(app.prefs.burn_eject),
        ),
        Style::default().fg(FG_MUTED),
    )]);

    frame.render_widget(
        Paragraph::new(vec![line1, line2]).style(Style::default().bg(BG_PANEL)),
        area,
    );
}

fn draw_browser(frame: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.focus == FocusPane::Browser;
    let border_color = if focused { ACCENT } else { FG_MUTED };
    let title = format!(
        " Browse{} : {} ",
        if focused { " [ACTIVE]" } else { "" },
        app.current_dir.display()
    );

    let visible_height = area.height.saturating_sub(2) as usize;
    if visible_height > 0 {
        if app.browser_selected < app.browser_scroll {
            app.browser_scroll = app.browser_selected;
        } else if app.browser_selected >= app.browser_scroll + visible_height {
            app.browser_scroll = app.browser_selected + 1 - visible_height;
        }
    }

    let items: Vec<ListItem> = app
        .entries
        .iter()
        .enumerate()
        .skip(app.browser_scroll)
        .take(visible_height.max(1))
        .map(|(idx, entry)| {
            let prefix = if entry.is_parent {
                "[UP] "
            } else if entry.is_dir {
                "[DIR] "
            } else {
                "      "
            };
            let is_sel = idx == app.browser_selected;
            let style = if is_sel {
                Style::default()
                    .fg(BG_DARK)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else if entry.is_dir {
                Style::default().fg(FG_PRIMARY).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(FG_MUTED)
            };
            ListItem::new(Line::from(Span::styled(
                format!("{prefix}{}", entry.name),
                style,
            )))
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border_color))
            .title(title)
            .style(Style::default().bg(BG_PANEL)),
    );

    frame.render_widget(list, area);
}

fn draw_workspace(frame: &mut Frame, app: &mut App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5), // Paths & split mode
            Constraint::Min(5),    // Disc preview
        ])
        .split(area);

    let src_text = app
        .prefs
        .source_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(none — press [S] on a folder)".to_string());
    let dst_text = app
        .prefs
        .dest_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(none — press [D] on a folder)".to_string());

    let info_lines = vec![
        Line::from(vec![
            Span::styled(" [S] Source: ", Style::default().fg(FG_MUTED)),
            Span::styled(src_text, Style::default().fg(ACCENT)),
        ]),
        Line::from(vec![
            Span::styled(" [D] Dest:   ", Style::default().fg(FG_MUTED)),
            Span::styled(dst_text, Style::default().fg(ACCENT)),
        ]),
        Line::from(vec![
            Span::styled(" [M] Mode:   ", Style::default().fg(FG_MUTED)),
            Span::styled(
                app.prefs.split_mode.label(),
                Style::default().fg(WARN_COLOR).add_modifier(Modifier::BOLD),
            ),
        ]),
    ];

    let top_cols = if app.cover_protocol.is_some() || app.cover_fallback_text.is_some() {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(30), Constraint::Length(16)])
            .split(chunks[0])
    } else {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(100)])
            .split(chunks[0])
    };

    frame.render_widget(
        Paragraph::new(info_lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(FG_MUTED))
                .title(" Project ")
                .style(Style::default().bg(BG_PANEL)),
        ),
        top_cols[0],
    );

    if top_cols.len() > 1 {
        let cover_block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(FG_MUTED))
            .title(" Cover ")
            .style(Style::default().bg(BG_PANEL));
        let inner = cover_block.inner(top_cols[1]);
        frame.render_widget(cover_block, top_cols[1]);
        if let Some(ref mut proto) = app.cover_protocol {
            frame.render_stateful_widget(StatefulImage::default(), inner, proto);
        } else if let Some(ref info) = app.cover_fallback_text {
            frame.render_widget(
                Paragraph::new(info.as_str())
                    .style(Style::default().fg(FG_MUTED))
                    .wrap(Wrap { trim: true }),
                inner,
            );
        }
    }

    app.preview_rect = chunks[1];
    draw_disc_preview(frame, app, chunks[1]);
}

fn draw_disc_preview(frame: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == FocusPane::DiscPreview;
    let border_color = if focused { ACCENT } else { FG_MUTED };
    let total_time: f64 = app.discs.iter().map(|d| d.total_seconds()).sum();
    let title = format!(
        " Disc Preview{} — {} disc(s), {} tracks, total {} ",
        if focused { " [ACTIVE]" } else { "" },
        app.discs.len(),
        app.tracks.len(),
        format_mm_ss(total_time)
    );

    let mut lines: Vec<Line> = Vec::new();
    if app.discs.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "  Select a folder with audio files in the browser and press [S] to preview discs.",
            Style::default().fg(FG_MUTED),
        )));
    } else {
        for disc in &app.discs {
            let mins = disc.total_seconds() / 60.0;
            let (cap_label, cap_color) = if mins > 80.0 {
                ("[OVERFLOW]", ERR_COLOR)
            } else if mins >= 74.0 {
                ("[NEAR LIMIT]", WARN_COLOR)
            } else {
                ("[OK]", OK_COLOR)
            };

            let burn_badge = match app.disc_state(disc.id) {
                DiscBurnState::Burned => (" [BURNED]", OK_COLOR),
                DiscBurnState::Failed => (" [FAILED]", ERR_COLOR),
                DiscBurnState::Pending => {
                    if app.disc_wavs_ready(disc) {
                        (" [WAV READY]", ACCENT)
                    } else {
                        (" [NEEDS CONVERT]", FG_MUTED)
                    }
                }
            };

            let fill_ratio = (disc.total_seconds() / app.splitter.limit_seconds).clamp(0.0, 1.0);
            let bar_w = 20usize;
            let filled = (fill_ratio * bar_w as f64).round() as usize;
            let bar = format!(
                "[{}{}]",
                "#".repeat(filled),
                "-".repeat(bar_w.saturating_sub(filled))
            );

            lines.push(Line::from(vec![
                Span::styled(
                    format!("CD {} ", disc.id),
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(
                        "({} tracks) {} {} ",
                        disc.tracks.len(),
                        format_mm_ss(disc.total_seconds()),
                        bar
                    ),
                    Style::default().fg(FG_PRIMARY),
                ),
                Span::styled(
                    cap_label,
                    Style::default().fg(cap_color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    burn_badge.0,
                    Style::default()
                        .fg(burn_badge.1)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));

            for (i, track) in disc.tracks.iter().enumerate() {
                let title_str = truncate(&track.title, 44);
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("  {:2}. {:<44} ", i + 1, title_str),
                        Style::default().fg(FG_MUTED),
                    ),
                    Span::styled(
                        format_mm_ss(track.duration),
                        Style::default().fg(FG_PRIMARY),
                    ),
                ]));
            }
            lines.push(Line::from(""));
        }
    }

    let preview = Paragraph::new(lines)
        .scroll((app.preview_scroll as u16, 0))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color))
                .title(title)
                .style(Style::default().bg(BG_PANEL)),
        );

    frame.render_widget(preview, area);
}

fn draw_action_bar(frame: &mut Frame, app: &mut App, area: Rect) {
    let ready = app.has_ready_discs();
    let buttons = [
        ("[S] Source", ActionButton::Source, true, ACCENT),
        ("[D] Dest", ActionButton::Dest, true, ACCENT),
        ("[N] NewDir", ActionButton::NewFolder, true, FG_PRIMARY),
        ("[M] Mode", ActionButton::Mode, true, WARN_COLOR),
        ("[C] Convert", ActionButton::Convert, ready, OK_COLOR),
        ("[B] Burn", ActionButton::Burn, ready, WARN_COLOR),
        ("[E] Erase RW", ActionButton::Erase, true, ERR_COLOR),
        ("[W] Download", ActionButton::Download, true, ACCENT),
        ("[F] Settings", ActionButton::Settings, true, ACCENT),
        ("[R] Refresh", ActionButton::Refresh, true, FG_PRIMARY),
        ("[Q] Quit", ActionButton::Quit, true, FG_MUTED),
    ];

    let constraints = vec![Constraint::Ratio(1, buttons.len() as u32); buttons.len()];
    let rects = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(constraints)
        .split(area);

    app.button_rects.clear();
    for (i, (label, id, enabled, color)) in buttons.iter().enumerate() {
        app.button_rects.push((rects[i], *id));
        let fg = if *enabled { *color } else { FG_MUTED };
        let widget = Paragraph::new(*label)
            .alignment(Alignment::Center)
            .style(Style::default().fg(fg).add_modifier(Modifier::BOLD))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(fg))
                    .style(Style::default().bg(BG_PANEL)),
            );
        frame.render_widget(widget, rects[i]);
    }
}

fn draw_status_bar(frame: &mut Frame, app: &App, area: Rect) {
    let (prefix, color) = if app.status_is_error {
        ("[ERROR] ", ERR_COLOR)
    } else {
        ("[INFO] ", OK_COLOR)
    };
    let bar = Paragraph::new(Line::from(vec![
        Span::styled(
            prefix,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(&app.status_message, Style::default().fg(FG_PRIMARY)),
    ]))
    .style(Style::default().bg(BG_PANEL));
    frame.render_widget(bar, area);
}

fn draw_modal(frame: &mut Frame, app: &App, modal: &Modal, area: Rect) {
    match modal {
        Modal::NewFolder {
            parent_dir,
            input,
            error,
        } => {
            let popup = centered_rect(60, 35, area);
            frame.render_widget(Clear, popup);
            let mut lines = vec![
                Line::from(Span::styled(
                    format!("Parent: {}", parent_dir.display()),
                    Style::default().fg(FG_MUTED),
                )),
                Line::from(""),
                Line::from(vec![
                    Span::styled("Folder name: ", Style::default().fg(FG_PRIMARY)),
                    Span::styled(
                        format!("{input}_"),
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(""),
            ];
            if let Some(err) = error {
                lines.push(Line::from(Span::styled(
                    format!("[ERROR] {err}"),
                    Style::default().fg(ERR_COLOR),
                )));
            }
            lines.push(Line::from(Span::styled(
                "[Enter] Create   [Esc] Cancel",
                Style::default().fg(FG_MUTED),
            )));
            frame.render_widget(
                Paragraph::new(lines).wrap(Wrap { trim: false }).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(ACCENT))
                        .title(" Create New Folder ")
                        .style(Style::default().bg(BG_PANEL)),
                ),
                popup,
            );
        }

        Modal::Settings {
            selected_row,
            device_input,
            editing_device,
            speed_idx,
            eject,
            normalize,
            cd_text,
            verify_after_burn,
            ..
        } => {
            let popup = centered_rect(68, 60, area);
            frame.render_widget(Clear, popup);

            let drive_hint = if app.detected_drives.is_empty() {
                "no drives auto-detected; press Enter to edit".to_string()
            } else {
                format!(
                    "{} detected (Left/Right to cycle, Enter to edit)",
                    app.detected_drives.len()
                )
            };

            let rows = [
                format!(
                    "Optical Drive:      {}{}",
                    device_input,
                    if *editing_device { "_ [EDITING]" } else { "" }
                ),
                format!(
                    "Burn Speed:         {}x (Left/Right)",
                    SPEED_OPTIONS[*speed_idx]
                ),
                format!("Eject After Burn:   [{}]", on_off(*eject)),
                format!("Normalize Audio:    [{}]", on_off(*normalize)),
                format!("Write CD-Text:      [{}]", on_off(*cd_text)),
                format!("Verify After Burn:  [{}]", on_off(*verify_after_burn)),
                "[ SAVE SETTINGS ]".to_string(),
            ];

            let mut lines = vec![
                Line::from(Span::styled(
                    format!("Drives: {drive_hint}"),
                    Style::default().fg(FG_MUTED),
                )),
                Line::from(Span::styled(
                    "Burn Mode: DAO (Disk-At-Once, gapless)",
                    Style::default().fg(FG_MUTED),
                )),
                Line::from(""),
            ];

            for (i, text) in rows.iter().enumerate() {
                let is_sel = i == *selected_row;
                let style = if is_sel {
                    Style::default()
                        .fg(BG_DARK)
                        .bg(ACCENT)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(FG_PRIMARY)
                };
                lines.push(Line::from(Span::styled(
                    format!(" {} {text} ", if is_sel { ">" } else { " " }),
                    style,
                )));
            }

            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "[Up/Down] Select  [Left/Right/Space] Change  [S] Save  [Esc] Cancel",
                Style::default().fg(FG_MUTED),
            )));

            frame.render_widget(
                Paragraph::new(lines).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(ACCENT))
                        .title(" Settings (saved to XDG config) ")
                        .style(Style::default().bg(BG_PANEL)),
                ),
                popup,
            );
        }

        Modal::BurnSelect { selected } => {
            let popup = centered_rect(68, 60, area);
            frame.render_widget(Clear, popup);

            let resume_idx = app.resume_start_index();
            let resume_disc_id = app.discs.get(resume_idx).map(|d| d.id).unwrap_or(1);
            let all_label = if app.failed_disc_id.is_some() {
                format!(
                    "Resume collection from failed CD {resume_disc_id} to CD {}",
                    app.discs.len()
                )
            } else if resume_idx > 0 {
                format!(
                    "Resume collection from pending CD {resume_disc_id} to CD {}",
                    app.discs.len()
                )
            } else {
                format!("Burn full collection (CD 1..CD {})", app.discs.len())
            };

            let mut lines = vec![
                Line::from(Span::styled(
                    "Choose what to burn (next step shows the full dry-run plan before writing):",
                    Style::default().fg(FG_MUTED),
                )),
                Line::from(""),
            ];

            let mut options = vec![all_label];
            for disc in &app.discs {
                let state = match app.disc_state(disc.id) {
                    DiscBurnState::Burned => "[BURNED]",
                    DiscBurnState::Failed => "[FAILED]",
                    DiscBurnState::Pending => {
                        if app.disc_wavs_ready(disc) {
                            "[WAV READY]"
                        } else {
                            "[NO WAV]"
                        }
                    }
                };
                options.push(format!(
                    "CD {} — {} tracks — {} {}",
                    disc.id,
                    disc.tracks.len(),
                    format_mm_ss(disc.total_seconds()),
                    state
                ));
            }

            for (idx, opt) in options.iter().enumerate() {
                let is_sel = idx == *selected;
                let style = if is_sel {
                    Style::default()
                        .fg(BG_DARK)
                        .bg(WARN_COLOR)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(FG_PRIMARY)
                };
                lines.push(Line::from(Span::styled(
                    format!(" {} {opt} ", if is_sel { ">" } else { " " }),
                    style,
                )));
            }

            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "[Up/Down] Choose  [Enter] Review Dry-Run Plan  [Esc] Cancel",
                Style::default().fg(FG_MUTED),
            )));

            frame.render_widget(
                Paragraph::new(lines).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(WARN_COLOR))
                        .title(" Select Disc to Burn ")
                        .style(Style::default().bg(BG_PANEL)),
                ),
                popup,
            );
        }

        Modal::DryRunConfirm { plan, scroll } => {
            let popup = centered_rect(76, 75, area);
            frame.render_widget(Clear, popup);

            let mut lines = vec![
                Line::from(Span::styled(
                    "DRY-RUN BURN PLAN — Review before writing to optical media",
                    Style::default().fg(WARN_COLOR).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    format!(
                        "Device: {} | Speed: {}x | Mode: DAO gapless | CD-Text: [{}] | Verify: [{}] | Eject: [{}]",
                        app.prefs.burn_device,
                        app.prefs.burn_speed,
                        on_off(app.prefs.cd_text),
                        on_off(app.prefs.verify_after_burn),
                        on_off(app.prefs.burn_eject)
                    ),
                    Style::default().fg(ACCENT),
                )),
                Line::from(""),
            ];

            for &disc_idx in &plan.disc_indices {
                let disc = &app.discs[disc_idx];
                let mins = disc.total_seconds() / 60.0;
                let cap_status = if mins > 80.0 {
                    "[OVERFLOW]"
                } else if mins >= 74.0 {
                    "[NEAR LIMIT]"
                } else {
                    "[OK]"
                };
                let wav_status = if app.disc_wavs_ready(disc) {
                    "[WAV READY]"
                } else {
                    "[MISSING WAV]"
                };
                lines.push(Line::from(Span::styled(
                    format!(
                        "CD {} — {} tracks — Total: {} {} {}",
                        disc.id,
                        disc.tracks.len(),
                        format_mm_ss(disc.total_seconds()),
                        cap_status,
                        wav_status
                    ),
                    Style::default().fg(FG_PRIMARY).add_modifier(Modifier::BOLD),
                )));
                for (i, track) in disc.tracks.iter().enumerate() {
                    lines.push(Line::from(Span::styled(
                        format!(
                            "   {:2}. {:<48} {}",
                            i + 1,
                            truncate(track.display_title(), 48),
                            format_mm_ss(track.duration)
                        ),
                        Style::default().fg(FG_MUTED),
                    )));
                }
                lines.push(Line::from(""));
            }

            lines.push(Line::from(Span::styled(
                "[Y] CONFIRM & START BURNING   |   [N / Esc] Cancel   |   [Up/Down] Scroll",
                Style::default().fg(OK_COLOR).add_modifier(Modifier::BOLD),
            )));

            frame.render_widget(
                Paragraph::new(lines).scroll((*scroll as u16, 0)).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(WARN_COLOR))
                        .title(" Dry-Run Plan & Explicit Confirmation ")
                        .style(Style::default().bg(BG_PANEL)),
                ),
                popup,
            );
        }

        Modal::Converting {
            logs,
            current_track,
            total_tracks,
            status_text,
            finished,
            failed,
            scroll,
        } => {
            let popup = centered_rect(74, 68, area);
            frame.render_widget(Clear, popup);

            let inner = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Min(5),
                    Constraint::Length(3),
                    Constraint::Length(2),
                ])
                .split(popup);

            let border_color = if *failed {
                ERR_COLOR
            } else if *finished {
                OK_COLOR
            } else {
                ACCENT
            };
            frame.render_widget(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(border_color))
                    .title(" Converting Audio to 44.1kHz 16-bit WAV ")
                    .style(Style::default().bg(BG_PANEL)),
                popup,
            );

            let log_lines: Vec<Line> = logs
                .iter()
                .map(|l| Line::from(Span::styled(l.as_str(), Style::default().fg(FG_PRIMARY))))
                .collect();
            frame.render_widget(
                Paragraph::new(log_lines)
                    .scroll((*scroll as u16, 0))
                    .block(Block::default().borders(Borders::ALL).title(" Log ")),
                inner[0],
            );

            let ratio = if *total_tracks > 0 {
                (*current_track as f64 / *total_tracks as f64).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let gauge = Gauge::default()
                .block(Block::default().borders(Borders::ALL).title(" Progress "))
                .gauge_style(Style::default().fg(OK_COLOR).bg(BG_DARK))
                .ratio(ratio)
                .label(format!("{current_track}/{total_tracks} tracks"));
            frame.render_widget(gauge, inner[1]);

            let footer = if *finished {
                format!("{status_text}  [Enter / Esc] Close")
            } else {
                format!("{status_text}  [C / Esc] Cancel")
            };
            frame.render_widget(
                Paragraph::new(footer)
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(FG_PRIMARY)),
                inner[2],
            );
        }

        Modal::Burning {
            title,
            phase,
            track,
            total_tracks,
            progress,
            status_text,
            logs,
            finished,
            failed,
            waiting_next_disc,
            scroll,
            ..
        } => {
            let popup = centered_rect(76, 72, area);
            frame.render_widget(Clear, popup);

            let inner = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Min(5),
                    Constraint::Length(3),
                    Constraint::Length(2),
                ])
                .split(popup);

            let phase_badge = match phase {
                BurnPhase::Preparing => "[PREPARING]",
                BurnPhase::Burning => "[BURNING]",
                BurnPhase::Fixating => "[FIXATING]",
                BurnPhase::Verifying => "[VERIFYING]",
                BurnPhase::Complete => "[COMPLETE]",
                BurnPhase::Error => "[ERROR]",
            };
            let border_color = if *failed {
                ERR_COLOR
            } else if *finished {
                OK_COLOR
            } else {
                WARN_COLOR
            };

            frame.render_widget(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(border_color))
                    .title(format!(" {title} {phase_badge} "))
                    .style(Style::default().bg(BG_PANEL)),
                popup,
            );

            let log_lines: Vec<Line> = logs
                .iter()
                .map(|l| Line::from(Span::styled(l.as_str(), Style::default().fg(FG_PRIMARY))))
                .collect();
            frame.render_widget(
                Paragraph::new(log_lines)
                    .scroll((*scroll as u16, 0))
                    .block(Block::default().borders(Borders::ALL).title(" wodim Log ")),
                inner[0],
            );

            let ratio = (*progress / 100.0).clamp(0.0, 1.0);
            let label = if *total_tracks > 0 {
                format!("{phase_badge} Track {track}/{total_tracks} ({progress:.0}%)")
            } else {
                format!("{phase_badge} ({progress:.0}%)")
            };
            let gauge = Gauge::default()
                .block(Block::default().borders(Borders::ALL).title(" Progress "))
                .gauge_style(Style::default().fg(border_color).bg(BG_DARK))
                .ratio(ratio)
                .label(label);
            frame.render_widget(gauge, inner[1]);

            let hint = if *waiting_next_disc {
                "[Enter] Burn Next Disc   [Esc] Pause & Close"
            } else if *finished {
                "[Enter / Esc] Close"
            } else {
                "[C / Esc] Cancel"
            };
            frame.render_widget(
                Paragraph::new(format!("{status_text}  |  {hint}"))
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(FG_PRIMARY)),
                inner[2],
            );
        }

        Modal::Download {
            url,
            editing_url,
            dest_dir,
            format,
            quality,
            skip_existing,
            probing,
            probe,
            selected_items,
            item_cursor,
            downloading,
            progress,
            status_text,
            logs,
            finished,
            failed,
            scroll,
        } => {
            let popup = centered_rect(80, 78, area);
            frame.render_widget(Clear, popup);

            let border_color = if *failed {
                ERR_COLOR
            } else if *finished {
                OK_COLOR
            } else {
                ACCENT
            };

            frame.render_widget(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(border_color))
                    .title(" Download Audio / Playlist (yt-dlp) ")
                    .style(Style::default().bg(BG_PANEL)),
                popup,
            );

            let inner = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Length(4), // URL & options
                    Constraint::Min(6),    // Playlist items or logs
                    Constraint::Length(3), // Progress gauge
                    Constraint::Length(2), // Hints
                ])
                .split(popup);

            let header_lines = vec![
                Line::from(vec![
                    Span::styled("URL: ", Style::default().fg(FG_MUTED)),
                    Span::styled(
                        format!("{url}{}", if *editing_url { "_ [TYPING]" } else { "" }),
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(Span::styled(
                    format!(
                        "Dest: {} | Format [F]: {} | Quality [Q]: {} | Skip existing [S]: [{}]",
                        dest_dir.display(),
                        format.as_str(),
                        if format.is_lossy() {
                            quality.as_str()
                        } else {
                            "lossless"
                        },
                        on_off(*skip_existing)
                    ),
                    Style::default().fg(FG_PRIMARY),
                )),
            ];
            frame.render_widget(Paragraph::new(header_lines), inner[0]);

            if *downloading || *finished {
                let log_lines: Vec<Line> = logs
                    .iter()
                    .map(|l| Line::from(Span::styled(l.as_str(), Style::default().fg(FG_PRIMARY))))
                    .collect();
                frame.render_widget(
                    Paragraph::new(log_lines).scroll((*scroll as u16, 0)).block(
                        Block::default()
                            .borders(Borders::ALL)
                            .title(" Download Log "),
                    ),
                    inner[1],
                );
            } else if let Some(p) = probe {
                let items: Vec<ListItem> = p
                    .items
                    .iter()
                    .enumerate()
                    .map(|(idx, it)| {
                        let checked = if selected_items.contains(&it.index) {
                            "[x]"
                        } else {
                            "[ ]"
                        };
                        let dur = it
                            .duration_seconds
                            .map(format_mm_ss)
                            .unwrap_or_else(|| "--:--".to_string());
                        let is_cur = idx == *item_cursor;
                        let style = if is_cur {
                            Style::default()
                                .fg(BG_DARK)
                                .bg(ACCENT)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(FG_PRIMARY)
                        };
                        ListItem::new(Line::from(Span::styled(
                            format!(
                                " {checked} {:2}. {} ({dur})",
                                it.index,
                                truncate(&it.title, 54)
                            ),
                            style,
                        )))
                    })
                    .collect();
                frame.render_widget(
                    List::new(items).block(Block::default().borders(Borders::ALL).title(format!(
                        " {} — {}/{} selected ",
                        truncate(&p.title, 40),
                        selected_items.len(),
                        p.item_count
                    ))),
                    inner[1],
                );
            } else {
                let msg = if *probing {
                    "Inspecting URL with yt-dlp..."
                } else {
                    "Enter a URL above and press [Enter] to inspect tracks before downloading."
                };
                frame.render_widget(
                    Paragraph::new(msg)
                        .style(Style::default().fg(FG_MUTED))
                        .block(Block::default().borders(Borders::ALL).title(" Tracks ")),
                    inner[1],
                );
            }

            let ratio = (*progress / 100.0).clamp(0.0, 1.0);
            let gauge = Gauge::default()
                .block(Block::default().borders(Borders::ALL).title(" Progress "))
                .gauge_style(Style::default().fg(border_color).bg(BG_DARK))
                .ratio(ratio)
                .label(format!("{progress:.0}%"));
            frame.render_widget(gauge, inner[2]);

            let hint = if *downloading {
                "[C / Esc] Cancel"
            } else if *finished {
                "[L] Load Downloaded Folder into Collection  |  [Enter / Esc] Close"
            } else if *editing_url {
                "[Enter] Probe URL  |  [Esc] Cancel"
            } else {
                "[Space] Toggle  [A] All/None  [F] Format  [Q] Quality  [D] Download  [U] Edit URL  [Esc] Close"
            };
            frame.render_widget(
                Paragraph::new(format!("{status_text}  |  {hint}"))
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(FG_PRIMARY)),
                inner[3],
            );
        }
    }
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vert[1])[1]
}

fn truncate(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}
