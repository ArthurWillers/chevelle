use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Gauge, List, ListItem, Paragraph, Wrap};
use ratatui_image::StatefulImage;

use crate::core::burner::BurnPhase;
use crate::core::downloader::ItemDownloadStatus;
use crate::core::splitter::format_mm_ss;
use crate::ui::app::{
    ActiveSection, App, DiscBurnState, FocusPane, Modal, SPEED_OPTIONS, TargetMedia, on_off,
};

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let t = app.theme.clone();
    frame.render_widget(Block::default().style(Style::default().bg(t.bg)), area);

    let root = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(25), Constraint::Min(50)])
        .split(area);

    draw_sidebar(frame, app, root[0]);
    draw_main_area(frame, app, root[1]);

    if let Some(modal) = app.modal.clone() {
        draw_modal(frame, app, &modal, area);
    }
}

fn draw_sidebar(frame: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.theme;
    let block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.sidebar_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Brand header
            Constraint::Length(7), // 5 nav items
            Constraint::Min(1),    // Spacer
            Constraint::Length(8), // Status footer (drive + tools + theme)
        ])
        .split(inner);

    // Brand
    let brand = Paragraph::new(vec![
        Line::from(Span::styled(
            " CHEVELLE",
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            " Audio CD Mastering",
            Style::default().fg(t.muted),
        )),
    ]);
    frame.render_widget(brand, rows[0]);

    // Navigation (5 unified sections matching chevelle-desktop)
    let nav_items = [
        (ActiveSection::Collection, "1", "Colecao"),
        (ActiveSection::Tagging, "2", "Etiquetar"),
        (ActiveSection::Discs, "3", "Discos"),
        (ActiveSection::Download, "4", "Baixar"),
        (ActiveSection::Settings, "5", "Configuracoes"),
    ];

    app.sidebar_rects.clear();
    let nav_rects = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(rows[1]);

    for (i, (sec, key, label)) in nav_items.iter().enumerate() {
        app.sidebar_rects.push((nav_rects[i], *sec));
        let active = app.section == *sec;
        let style = if active {
            Style::default()
                .fg(t.accent_fg)
                .bg(t.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(t.fg)
        };
        let marker = if active { ">" } else { " " };
        frame.render_widget(
            Paragraph::new(format!(" {marker} [{key}] {label}")).style(style),
            nav_rects[i],
        );
    }

    // Sidebar footer: optical drive, tools, live Omarchy theme
    let drive_line = if let Some(first) = app.detected_drives.first() {
        format!(" Drive: {}", first.device)
    } else {
        " Drive: nenhum local".to_string()
    };
    let tool_badge = |ok: bool| if ok { "OK" } else { "--" };
    let footer_lines = vec![
        Line::from(Span::styled(
            " ─────────────────────",
            Style::default().fg(t.border),
        )),
        Line::from(Span::styled(
            drive_line,
            Style::default().fg(if app.detected_drives.is_empty() {
                t.muted
            } else {
                t.ok
            }),
        )),
        Line::from(Span::styled(
            format!(
                " ffmpeg [{}]  wodim [{}]",
                tool_badge(app.tools.ffmpeg),
                tool_badge(app.tools.wodim)
            ),
            Style::default().fg(t.muted),
        )),
        Line::from(Span::styled(
            format!(
                " fpcalc [{}]  yt-dlp[{}]",
                tool_badge(app.tools.fpcalc),
                tool_badge(app.tools.ytdlp)
            ),
            Style::default().fg(t.muted),
        )),
        Line::from(Span::styled(
            format!(" Speed: {}x | DAO", app.prefs.burn_speed),
            Style::default().fg(t.muted),
        )),
        Line::from(Span::styled(
            format!(" Tema: {}", t.label()),
            Style::default().fg(t.muted),
        )),
    ];
    frame.render_widget(Paragraph::new(footer_lines), rows[3]);
}

fn draw_main_area(frame: &mut Frame, app: &mut App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // Clean section header + thin divider
            Constraint::Min(10),   // Content
            Constraint::Length(1), // Compact status + contextual shortcuts
        ])
        .split(area);

    draw_section_header(frame, app, cols[0]);

    match app.section {
        ActiveSection::Collection => draw_collection_view(frame, app, cols[1]),
        ActiveSection::Tagging => draw_tagging_view(frame, app, cols[1]),
        ActiveSection::Discs => draw_discs_view(frame, app, cols[1]),
        ActiveSection::Download => draw_download_view(frame, app, cols[1]),
        ActiveSection::Settings => draw_settings_view(frame, app, cols[1]),
    }

    draw_status_bar(frame, app, cols[2]);
}

fn draw_section_header(frame: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    let (title, hint) = match app.section {
        ActiveSection::Collection => (
            "1 · Colecao",
            "[S] Source  [D] Dest  [N] NewDir  [F] Settings  [R] Refresh  [Q] Quit",
        ),
        ActiveSection::Tagging => (
            "2 · Etiquetar (CLI: chevelle identify / tag-apply)",
            "[1] Colecao  [3] Discos  [4] Baixar  [F] Settings  [T] Reload Theme",
        ),
        ActiveSection::Discs => match app.target_media {
            TargetMedia::AudioCd => (
                "3 · Discos · Alvo: CD (~80 min)",
                "[G] Pendrive  [Z] Expandir/Recolher  [M] Mode  [C] Convert  [B] Burn",
            ),
            TargetMedia::UsbPendrive => (
                "3 · Discos · Alvo: Pendrive (USB)",
                "[G] Audio CD  [K] Capacidade  [M] Layout  [X] Exportar para Pendrive",
            ),
        },
        ActiveSection::Download => (
            "4 · Baixar (yt-dlp)",
            "[U] URL  [Enter/P] Carregar playlist  [Space] Marcar  [A] Todas/Nenhuma  [D] Baixar",
        ),
        ActiveSection::Settings => (
            "5 · Configuracoes (XDG config.toml)",
            "[Up/Down] Campo  [Enter/Space] Editar/Alternar  [V] Mostrar/Ocultar chave  [S] Salvar",
        ),
    };

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let line = Line::from(vec![
        Span::styled(
            format!(" {title}"),
            Style::default().fg(t.fg).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("   {hint}"), Style::default().fg(t.muted)),
    ]);
    frame.render_widget(Paragraph::new(line), rows[0]);

    let divider = "─".repeat(area.width as usize);
    frame.render_widget(
        Paragraph::new(divider).style(Style::default().fg(t.border)),
        rows[1],
    );
}

fn draw_collection_view(frame: &mut Frame, app: &mut App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(36), Constraint::Percentage(64)])
        .split(area);

    app.browser_rect = cols[0];
    draw_browser(frame, app, cols[0]);
    draw_workspace(frame, app, cols[1]);
}

fn draw_browser(frame: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.theme;
    let focused = app.focus == FocusPane::Browser;
    let border_color = if focused { t.accent } else { t.border };
    let title = format!(
        " Pastas{} : {} ",
        if focused { " [ATIVO]" } else { "" },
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
                    .fg(t.accent_fg)
                    .bg(t.accent)
                    .add_modifier(Modifier::BOLD)
            } else if entry.is_dir {
                Style::default().fg(t.fg).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(t.muted)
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
            .style(Style::default().bg(t.surface)),
    );

    frame.render_widget(list, area);
}

fn draw_workspace(frame: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme.clone();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(5), Constraint::Min(5)])
        .split(area);

    let src_text = app
        .prefs
        .source_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(nenhuma — pressione [S] em uma pasta)".to_string());
    let dst_text = app
        .prefs
        .dest_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(nenhuma — pressione [D] em uma pasta)".to_string());

    let info_lines = vec![
        Line::from(vec![
            Span::styled(" [S] Origem:  ", Style::default().fg(t.muted)),
            Span::styled(src_text, Style::default().fg(t.accent)),
        ]),
        Line::from(vec![
            Span::styled(" [D] Destino: ", Style::default().fg(t.muted)),
            Span::styled(dst_text, Style::default().fg(t.accent)),
        ]),
        Line::from(vec![
            Span::styled(" [M] Divisao: ", Style::default().fg(t.muted)),
            Span::styled(
                app.prefs.split_mode.label(),
                Style::default().fg(t.warn).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(
                    "  | Norm:[{}] CD-Text:[{}] Verify:[{}]",
                    on_off(app.prefs.normalize_audio),
                    on_off(app.prefs.cd_text),
                    on_off(app.prefs.verify_after_burn)
                ),
                Style::default().fg(t.muted),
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
                .border_style(Style::default().fg(t.border))
                .title(" Projeto ")
                .style(Style::default().bg(t.surface)),
        ),
        top_cols[0],
    );

    if top_cols.len() > 1 {
        let cover_block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(t.border))
            .title(" Capa ")
            .style(Style::default().bg(t.surface));
        let inner = cover_block.inner(top_cols[1]);
        frame.render_widget(cover_block, top_cols[1]);
        if let Some(ref mut proto) = app.cover_protocol {
            frame.render_stateful_widget(StatefulImage::default(), inner, proto);
        } else if let Some(ref info) = app.cover_fallback_text {
            frame.render_widget(
                Paragraph::new(info.as_str())
                    .style(Style::default().fg(t.muted))
                    .wrap(Wrap { trim: true }),
                inner,
            );
        }
    }

    app.preview_rect = chunks[1];
    draw_disc_preview(frame, app, chunks[1]);
}

fn draw_tagging_view(frame: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme.clone();
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(28), Constraint::Min(30)])
        .split(area);

    // Left panel: cover + folder summary
    let cover_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(t.border))
        .title(" Capa & Resumo ")
        .style(Style::default().bg(t.surface));
    let left_inner = cover_block.inner(cols[0]);
    frame.render_widget(cover_block, cols[0]);

    let left_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(12), Constraint::Min(4)])
        .split(left_inner);

    if let Some(ref mut proto) = app.cover_protocol {
        frame.render_stateful_widget(StatefulImage::default(), left_rows[0], proto);
    } else {
        let msg = app
            .cover_fallback_text
            .as_deref()
            .unwrap_or("Sem capa embutida");
        frame.render_widget(
            Paragraph::new(msg)
                .alignment(Alignment::Center)
                .style(Style::default().fg(t.muted)),
            left_rows[0],
        );
    }

    let cover_origin = app
        .cover_fallback_text
        .as_deref()
        .map(|s| format!("Origem: Embutida ({s})"))
        .unwrap_or_else(|| "Origem: Sem capa embutida".to_string());

    let info = vec![
        Line::from(Span::styled(cover_origin, Style::default().fg(t.muted))),
        Line::from(Span::styled(
            format!("Faixas: {}", app.tracks.len()),
            Style::default().fg(t.fg).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!(
                "fpcalc: {}",
                if app.tools.fpcalc {
                    "disponivel"
                } else {
                    "ausente (fallback texto)"
                }
            ),
            Style::default().fg(if app.tools.fpcalc { t.ok } else { t.warn }),
        )),
        Line::from(Span::styled(
            if app.prefs.acoustid_api_key.is_some() {
                "AcoustID key: configurada ([5] editar)"
            } else {
                "AcoustID key: ausente -> [5] Abrir Configuracoes"
            },
            Style::default().fg(if app.prefs.acoustid_api_key.is_some() {
                t.ok
            } else {
                t.warn
            }),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "Album: chevelle identify <pasta>",
            Style::default().fg(t.accent),
        )),
        Line::from(Span::styled(
            "Mista: chevelle identify --per-track <pasta>",
            Style::default().fg(t.accent),
        )),
        Line::from(Span::styled(
            "IA opcional: chevelle ai-assist <pasta>",
            Style::default().fg(t.muted),
        )),
    ];
    frame.render_widget(Paragraph::new(info).wrap(Wrap { trim: true }), left_rows[1]);

    // Right panel: track metadata table
    let mut lines = Vec::new();
    if app.tracks.is_empty() {
        lines.push(Line::from(Span::styled(
            "  Selecione uma pasta de audio na aba [1] Colecao para inspecionar as tags.",
            Style::default().fg(t.muted),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            format!(
                "  {:<4} {:<32} {:<24} {:>6}",
                "#", "Titulo", "Artista / Album", "Dur."
            ),
            Style::default().fg(t.muted).add_modifier(Modifier::BOLD),
        )));
        for (i, tr) in app.tracks.iter().enumerate() {
            let meta = match (&tr.tags.artist, &tr.tags.album) {
                (Some(a), Some(al)) => format!("{a} — {al}"),
                (Some(a), None) => a.clone(),
                (None, Some(al)) => al.clone(),
                (None, None) => "(sem tags)".to_string(),
            };
            lines.push(Line::from(vec![
                Span::styled(format!("  {:>2}.  ", i + 1), Style::default().fg(t.muted)),
                Span::styled(
                    format!("{:<32} ", truncate(tr.display_title(), 32)),
                    Style::default().fg(t.fg),
                ),
                Span::styled(
                    format!("{:<24} ", truncate(&meta, 24)),
                    Style::default().fg(t.muted),
                ),
                Span::styled(format_mm_ss(tr.duration), Style::default().fg(t.accent)),
            ]));
        }
    }

    frame.render_widget(
        Paragraph::new(lines)
            .scroll((app.preview_scroll as u16, 0))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(t.border))
                    .title(" Metadados das Faixas ")
                    .style(Style::default().bg(t.surface)),
            ),
        cols[1],
    );
}

fn draw_discs_view(frame: &mut Frame, app: &mut App, area: Rect) {
    app.preview_rect = area;
    match app.target_media {
        TargetMedia::AudioCd => draw_disc_preview(frame, app, area),
        TargetMedia::UsbPendrive => draw_usb_preview(frame, app, area),
    }
}

fn draw_usb_preview(frame: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    let mut lines: Vec<Line> = Vec::new();

    let dest_str = app
        .prefs
        .dest_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(defina a pasta do pendrive com [D] na aba 1)".to_string());

    if let Some(ref plan) = app.usb_plan {
        let cap_status = if plan.fits { "[CABE]" } else { "[EXCEDE]" };
        let cap_color = if plan.fits { t.ok } else { t.err };
        lines.push(Line::from(vec![
            Span::styled(" Capacidade [K]: ", Style::default().fg(t.muted)),
            Span::styled(
                plan.capacity.label(),
                Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
            ),
            Span::styled("  |  Layout [M]: ", Style::default().fg(t.muted)),
            Span::styled(plan.layout.label(), Style::default().fg(t.fg)),
            Span::styled(
                format!("  |  Total: {:.1} MB ", plan.total_mb),
                Style::default().fg(t.fg),
            ),
            Span::styled(
                cap_status,
                Style::default().fg(cap_color).add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(vec![
            Span::styled(" Destino Pendrive: ", Style::default().fg(t.muted)),
            Span::styled(dest_str, Style::default().fg(t.accent)),
        ]));
        lines.push(Line::from(""));

        for (i, entry) in plan.entries.iter().enumerate() {
            let mb = entry.size_bytes as f64 / (1024.0 * 1024.0);
            let cover_badge = if entry.has_cover { "[CAPA]" } else { "[--]" };
            let cover_color = if entry.has_cover { t.ok } else { t.warn };
            lines.push(Line::from(vec![
                Span::styled(format!("  {:>3}. ", i + 1), Style::default().fg(t.muted)),
                Span::styled(
                    format!("{:<50} ", truncate(&entry.relative_dest, 50)),
                    Style::default().fg(t.fg),
                ),
                Span::styled(
                    format!("{cover_badge:<7}"),
                    Style::default().fg(cover_color),
                ),
                Span::styled(format!("{mb:>5.1} MB"), Style::default().fg(t.muted)),
            ]));
        }
    } else {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "  Selecione uma pasta com audio em [1] Colecao para organizar no Pendrive (USB).",
            Style::default().fg(t.muted),
        )));
    }

    frame.render_widget(
        Paragraph::new(lines)
            .scroll((app.preview_scroll as u16, 0))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(t.accent))
                    .title(" Pendrive (USB / exFAT) — [X] Exportar  [E] Formatar exFAT ")
                    .style(Style::default().bg(t.surface)),
            ),
        area,
    );
}

fn draw_disc_preview(frame: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    let focused = app.focus == FocusPane::DiscPreview || app.section == ActiveSection::Discs;
    let border_color = if focused { t.accent } else { t.border };
    let total_time: f64 = app.discs.iter().map(|d| d.total_seconds()).sum();
    let title = format!(
        " Plano de Discos — {} disco(s), {} faixas, total {} ",
        app.discs.len(),
        app.tracks.len(),
        format_mm_ss(total_time)
    );

    let mut lines: Vec<Line> = Vec::new();
    if app.discs.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "  Selecione uma pasta com audio em [1] Colecao e pressione [S] para montar os discos.",
            Style::default().fg(t.muted),
        )));
    } else {
        for disc in &app.discs {
            let mins = disc.total_seconds() / 60.0;
            let (cap_label, cap_color) = if mins > 80.0 {
                ("[OVERFLOW]", t.err)
            } else if mins >= 74.0 {
                ("[NEAR LIMIT]", t.warn)
            } else {
                ("[OK]", t.ok)
            };

            let burn_badge = match app.disc_state(disc.id) {
                DiscBurnState::Burned => (" [GRAVADO]", t.ok),
                DiscBurnState::Failed => (" [FALHOU]", t.err),
                DiscBurnState::Pending => {
                    if app.disc_wavs_ready(disc) {
                        (" [WAV PRONTO]", t.accent)
                    } else {
                        (" [CONVERTER]", t.muted)
                    }
                }
            };

            let fill_ratio = (disc.total_seconds() / app.splitter.limit_seconds).clamp(0.0, 1.0);
            let bar_w = 18usize;
            let filled = (fill_ratio * bar_w as f64).round() as usize;
            let bar = format!(
                "[{}{}]",
                "█".repeat(filled),
                "░".repeat(bar_w.saturating_sub(filled))
            );

            let collapsed = app.collapsed_discs.contains(&disc.id);
            let arrow = if collapsed { "▸" } else { "▾" };
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {arrow} CD {} ", disc.id),
                    Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(
                        "({} faixas) {} {} ",
                        disc.tracks.len(),
                        format_mm_ss(disc.total_seconds()),
                        bar
                    ),
                    Style::default().fg(t.fg),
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

            if !collapsed {
                for (i, track) in disc.tracks.iter().enumerate() {
                    let title_str = truncate(track.display_title(), 46);
                    lines.push(Line::from(vec![
                        Span::styled(
                            format!("   {:2}. {:<46} ", i + 1, title_str),
                            Style::default().fg(t.muted),
                        ),
                        Span::styled(format_mm_ss(track.duration), Style::default().fg(t.fg)),
                    ]));
                }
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
                .style(Style::default().bg(t.surface)),
        );

    frame.render_widget(preview, area);
}

fn draw_download_view(frame: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    let dl = &app.download;

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4), // URL + format/dest controls
            Constraint::Length(3), // Overall playlist progress bar
            Constraint::Min(6),    // Per-track list with checkbox + individual progress bar
            Constraint::Length(1), // Action footer
        ])
        .split(area);

    // URL & controls
    let url_display = if dl.url.is_empty() && !dl.editing_url {
        "(pressione [U] para colar a URL da playlist ou faixa)".to_string()
    } else {
        format!("{}{}", dl.url, if dl.editing_url { "_" } else { "" })
    };
    let header_lines = vec![
        Line::from(vec![
            Span::styled(" [U] URL: ", Style::default().fg(t.muted)),
            Span::styled(
                url_display,
                Style::default()
                    .fg(if dl.editing_url { t.accent } else { t.fg })
                    .add_modifier(if dl.editing_url {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Span::styled(
                if dl.probing {
                    "  [CARREGANDO PLAYLIST...]"
                } else {
                    "  [Enter/P: Carregar playlist]"
                },
                Style::default().fg(t.accent),
            ),
        ]),
        Line::from(Span::styled(
            format!(
                " Destino: {} | [F] {} | [X] {} | [V] Subpasta: [{}] | [S] Rebaixar: [{}]",
                dl.dest_dir.display(),
                dl.format.as_str(),
                if dl.format.is_lossy() {
                    dl.quality.as_str()
                } else {
                    "lossless"
                },
                on_off(dl.create_playlist_subfolder),
                on_off(!dl.skip_existing)
            ),
            Style::default().fg(t.muted),
        )),
    ];
    frame.render_widget(
        Paragraph::new(header_lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(if dl.editing_url { t.accent } else { t.border }))
                .style(Style::default().bg(t.surface)),
        ),
        rows[0],
    );

    // Overall playlist progress bar
    let overall_ratio = (dl.overall_percent / 100.0).clamp(0.0, 1.0);
    let overall_label = if dl.downloading {
        format!(
            "{}/{} faixas · {:.0}%{}{}",
            dl.current_item,
            dl.total_items.max(1),
            dl.overall_percent,
            dl.speed
                .as_deref()
                .map(|s| format!(" · {s}"))
                .unwrap_or_default(),
            dl.eta
                .as_deref()
                .map(|e| format!(" · ETA {e}"))
                .unwrap_or_default(),
        )
    } else if let Some(ref saved) = dl.finished_dir {
        format!(
            "Concluido (100%) — [L] abrir pasta na Colecao ({})",
            saved.display()
        )
    } else if let Some(ref p) = dl.probe {
        format!(
            "{} — {}/{} selecionadas (pronto para [D] Baixar)",
            truncate(&p.title, 36),
            dl.selected_items.len(),
            p.item_count
        )
    } else {
        "Passo 1: informe uma URL e carregue a playlist antes de baixar".to_string()
    };

    let gauge_color = if dl.error.is_some() {
        t.err
    } else if dl.finished_dir.is_some() {
        t.ok
    } else {
        t.accent
    };
    let overall_gauge = Gauge::default()
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(t.border))
                .title(" Progresso Geral da Playlist ")
                .style(Style::default().bg(t.surface)),
        )
        .gauge_style(Style::default().fg(gauge_color).bg(t.bg))
        .ratio(overall_ratio)
        .label(overall_label);
    frame.render_widget(overall_gauge, rows[1]);

    // Per-track list with checkbox + individual progress bar & status
    if let Some(ref p) = dl.probe {
        let items: Vec<ListItem> = p
            .items
            .iter()
            .enumerate()
            .map(|(idx, it)| {
                let checked = if dl.selected_items.contains(&it.index) {
                    "[x]"
                } else {
                    "[ ]"
                };
                let dur = it
                    .duration_seconds
                    .map(format_mm_ss)
                    .unwrap_or_else(|| "--:--".to_string());

                let prog = dl.item_progress.get(&it.index);
                let (bar_str, status_str, status_color) = match prog {
                    Some(pr) => {
                        let filled = ((pr.percent / 100.0).clamp(0.0, 1.0) * 10.0).round() as usize;
                        let bar = format!(
                            "[{}{}]",
                            "█".repeat(filled),
                            "░".repeat(10usize.saturating_sub(filled))
                        );
                        match pr.status {
                            ItemDownloadStatus::Queued => (bar, "Aguardando".to_string(), t.muted),
                            ItemDownloadStatus::Downloading => {
                                (bar, format!("Baixando {:>3.0}%", pr.percent), t.accent)
                            }
                            ItemDownloadStatus::Completed => {
                                ("[██████████]".to_string(), "Concluida".to_string(), t.ok)
                            }
                            ItemDownloadStatus::Skipped => {
                                let lbl = if it.already_downloaded && !dl.downloading {
                                    "Ja baixada"
                                } else {
                                    "Pulada"
                                };
                                ("[██████████]".to_string(), lbl.to_string(), t.warn)
                            }
                            ItemDownloadStatus::Error => (bar, "Erro".to_string(), t.err),
                        }
                    }
                    None => (
                        "[░░░░░░░░░░]".to_string(),
                        "Aguardando".to_string(),
                        t.muted,
                    ),
                };

                let is_cur = idx == dl.item_cursor;
                let row_bg = if is_cur { t.border } else { t.surface };
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!(" {checked} {:>2}. ", it.index),
                        Style::default().fg(t.accent).bg(row_bg),
                    ),
                    Span::styled(
                        format!("{:<36} ", truncate(&it.title, 36)),
                        Style::default().fg(t.fg).bg(row_bg),
                    ),
                    Span::styled(format!("{dur}  "), Style::default().fg(t.muted).bg(row_bg)),
                    Span::styled(
                        format!("{bar_str} "),
                        Style::default().fg(status_color).bg(row_bg),
                    ),
                    Span::styled(
                        format!("{status_str:<14}"),
                        Style::default()
                            .fg(status_color)
                            .bg(row_bg)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]))
            })
            .collect();

        let all_selected = dl.selected_items.len() == p.items.len();
        let toggle_hint = if all_selected {
            "[A] Desmarcar todas"
        } else {
            "[A] Selecionar todas"
        };
        frame.render_widget(
            List::new(items).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(t.border))
                    .title(format!(
                        " Faixas ({}/{}) · {toggle_hint} · [Space] Marcar ",
                        dl.selected_items.len(),
                        p.item_count
                    ))
                    .style(Style::default().bg(t.surface)),
            ),
            rows[2],
        );
    } else {
        let empty_msg = if let Some(ref err) = dl.error {
            format!("[ERRO] {err}")
        } else if dl.probing {
            "Carregando faixas da playlist via yt-dlp...".to_string()
        } else {
            "Cole uma URL ([U]) e pressione [Enter] para listar as musicas antes de baixar."
                .to_string()
        };
        frame.render_widget(
            Paragraph::new(empty_msg)
                .alignment(Alignment::Center)
                .style(Style::default().fg(if dl.error.is_some() { t.err } else { t.muted }))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(t.border))
                        .title(" Faixas da Playlist ")
                        .style(Style::default().bg(t.surface)),
                ),
            rows[2],
        );
    }

    let action_hint = if dl.downloading {
        " [C / Esc] Cancelar download"
    } else if dl.finished_dir.is_some() {
        " [L] Abrir pasta baixada na Colecao  ·  [U] Nova URL"
    } else if dl.probe.is_some() {
        " [Space] Marcar faixa  ·  [A] Todas/Nenhuma  ·  [D] Baixar selecionadas  ·  [F] Formato  ·  [X] Qualidade"
    } else {
        " [U] Informar URL  ·  [Enter] Carregar playlist"
    };
    frame.render_widget(
        Paragraph::new(action_hint).style(Style::default().fg(t.muted)),
        rows[3],
    );
}

fn draw_settings_view(frame: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    let p = &app.prefs;
    let st = &app.settings;

    let api_display = match p.acoustid_api_key.as_deref() {
        Some(k) if !k.is_empty() => {
            if st.show_api_key {
                k.to_string()
            } else {
                "••••••••••••".to_string()
            }
        }
        _ => "(nao configurada)".to_string(),
    };

    let ai_key_display = match p.ai_api_key.as_deref() {
        Some(k) if !k.is_empty() => {
            if st.show_api_key {
                k.to_string()
            } else {
                "************".to_string()
            }
        }
        _ => "(nao configurada)".to_string(),
    };

    let rows: [(&str, String); 21] = [
        (
            "Pasta da colecao (source_path)",
            p.source_path
                .as_ref()
                .map(|x| x.display().to_string())
                .unwrap_or_else(|| "(nenhuma)".into()),
        ),
        (
            "Pasta de download (download_dir)",
            p.download_dir
                .as_ref()
                .map(|x| x.display().to_string())
                .unwrap_or_else(|| "(padrao ~/Music)".into()),
        ),
        ("AcoustID API key ([V] mostrar/ocultar)", api_display),
        (
            "Download · Formato padrao",
            p.download_format.as_str().to_string(),
        ),
        (
            "Download · Qualidade / bitrate",
            p.download_quality.as_str().to_string(),
        ),
        (
            "Download · Subpasta da playlist",
            format!("[{}]", on_off(p.download_playlist_subfolder)),
        ),
        (
            "Download · Pular ja baixados",
            format!("[{}]", on_off(p.download_skip_existing)),
        ),
        (
            "Download · Cookies navegador (opcional)",
            p.download_cookies_browser
                .clone()
                .unwrap_or_else(|| "(desativado)".into()),
        ),
        (
            "Gravacao · Dispositivo (burn_device)",
            p.burn_device.clone(),
        ),
        ("Gravacao · Velocidade", format!("{}x", p.burn_speed)),
        (
            "Gravacao · Ejetar ao terminar",
            format!("[{}]", on_off(p.burn_eject)),
        ),
        (
            "Gravacao · Normalizar audio",
            format!("[{}]", on_off(p.normalize_audio)),
        ),
        ("Gravacao · CD-Text", format!("[{}]", on_off(p.cd_text))),
        (
            "Gravacao · Verificacao pos-gravacao",
            format!("[{}]", on_off(p.verify_after_burn)),
        ),
        (
            "Gravacao · Modo de divisao",
            p.split_mode.label().to_string(),
        ),
        (
            "IA opcional · Ativar (ai_enabled)",
            format!("[{}]", on_off(p.ai_enabled)),
        ),
        (
            "IA opcional · Provedor (ai_provider)",
            p.ai_provider.as_str().to_string(),
        ),
        (
            "IA opcional · Base URL (ai_base_url)",
            p.ai_base_url
                .clone()
                .unwrap_or_else(|| "(padrao do provedor)".into()),
        ),
        (
            "IA opcional · Modelo (ai_model)",
            p.ai_model.clone().unwrap_or_else(|| "(vazio)".into()),
        ),
        (
            "IA opcional · API key ([V] mostrar/ocultar)",
            ai_key_display,
        ),
        (
            "IA opcional · Comando ACP (ai_acp_command)",
            p.ai_acp_command
                .clone()
                .unwrap_or_else(|| "(desativado)".into()),
        ),
    ];

    let mut lines = vec![
        Line::from(Span::styled(
            format!(
                " fpcalc: {}  |  Chave gratuita: https://acoustid.org/new-application  |  Instalar: sudo pacman -S chromaprint",
                if app.tools.fpcalc { "OK" } else { "ausente" }
            ),
            Style::default().fg(if app.tools.fpcalc { t.ok } else { t.warn }),
        )),
        Line::from(""),
    ];

    for (idx, (label, val)) in rows.iter().enumerate() {
        let selected = idx == st.cursor;
        let shown_val = if selected && st.editing {
            format!("{}_ [EDITANDO]", st.edit_buf)
        } else {
            val.clone()
        };
        let style = if selected {
            Style::default()
                .fg(t.accent_fg)
                .bg(t.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(t.fg)
        };
        lines.push(Line::from(Span::styled(
            format!(
                " {} {:<40} {}",
                if selected { ">" } else { " " },
                label,
                shown_val
            ),
            style,
        )));
    }

    if let Some(ref fb) = st.feedback {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!(" {fb}"),
            Style::default().fg(t.ok).add_modifier(Modifier::BOLD),
        )));
    }

    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(t.border))
                .title(" Preferencias (salvas em ~/.config/chevelle/config.toml) ")
                .style(Style::default().bg(t.surface)),
        ),
        area,
    );
}

fn draw_status_bar(frame: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    let (prefix, color) = if app.status_is_error {
        ("[ERRO] ", t.err)
    } else {
        ("[OK] ", t.ok)
    };
    let bar = Paragraph::new(Line::from(vec![
        Span::styled(
            format!(" {prefix}"),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(&app.status_message, Style::default().fg(t.fg)),
    ]))
    .style(Style::default().bg(t.sidebar_bg));
    frame.render_widget(bar, area);
}

fn draw_modal(frame: &mut Frame, app: &App, modal: &Modal, area: Rect) {
    let t = &app.theme;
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
                    Style::default().fg(t.muted),
                )),
                Line::from(""),
                Line::from(vec![
                    Span::styled("Folder name: ", Style::default().fg(t.fg)),
                    Span::styled(
                        format!("{input}_"),
                        Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(""),
            ];
            if let Some(err) = error {
                lines.push(Line::from(Span::styled(
                    format!("[ERROR] {err}"),
                    Style::default().fg(t.err),
                )));
            }
            lines.push(Line::from(Span::styled(
                "[Enter] Create   [Esc] Cancel",
                Style::default().fg(t.muted),
            )));
            frame.render_widget(
                Paragraph::new(lines).wrap(Wrap { trim: false }).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(t.accent))
                        .title(" Create New Folder ")
                        .style(Style::default().bg(t.surface)),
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
                    Style::default().fg(t.muted),
                )),
                Line::from(Span::styled(
                    "Burn Mode: DAO (Disk-At-Once, gapless)",
                    Style::default().fg(t.muted),
                )),
                Line::from(""),
            ];

            for (i, text) in rows.iter().enumerate() {
                let is_sel = i == *selected_row;
                let style = if is_sel {
                    Style::default()
                        .fg(t.accent_fg)
                        .bg(t.accent)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(t.fg)
                };
                lines.push(Line::from(Span::styled(
                    format!(" {} {text} ", if is_sel { ">" } else { " " }),
                    style,
                )));
            }

            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "[Up/Down] Select  [Left/Right/Space] Change  [S] Save  [Esc] Cancel",
                Style::default().fg(t.muted),
            )));

            frame.render_widget(
                Paragraph::new(lines).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(t.accent))
                        .title(" Settings (XDG config) ")
                        .style(Style::default().bg(t.surface)),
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
                    Style::default().fg(t.muted),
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
                        .fg(t.accent_fg)
                        .bg(t.accent)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(t.fg)
                };
                lines.push(Line::from(Span::styled(
                    format!(" {} {opt} ", if is_sel { ">" } else { " " }),
                    style,
                )));
            }

            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "[Up/Down] Choose  [Enter] Review Dry-Run Plan  [Esc] Cancel",
                Style::default().fg(t.muted),
            )));

            frame.render_widget(
                Paragraph::new(lines).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(t.warn))
                        .title(" Select Disc to Burn ")
                        .style(Style::default().bg(t.surface)),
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
                    Style::default().fg(t.warn).add_modifier(Modifier::BOLD),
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
                    Style::default().fg(t.accent),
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
                    Style::default().fg(t.fg).add_modifier(Modifier::BOLD),
                )));
                for (i, track) in disc.tracks.iter().enumerate() {
                    lines.push(Line::from(Span::styled(
                        format!(
                            "   {:2}. {:<48} {}",
                            i + 1,
                            truncate(track.display_title(), 48),
                            format_mm_ss(track.duration)
                        ),
                        Style::default().fg(t.muted),
                    )));
                }
                lines.push(Line::from(""));
            }

            lines.push(Line::from(Span::styled(
                "[Y] CONFIRM & START BURNING   |   [N / Esc] Cancel   |   [Up/Down] Scroll",
                Style::default().fg(t.ok).add_modifier(Modifier::BOLD),
            )));

            frame.render_widget(
                Paragraph::new(lines).scroll((*scroll as u16, 0)).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(t.warn))
                        .title(" Dry-Run Plan & Explicit Confirmation ")
                        .style(Style::default().bg(t.surface)),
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
                t.err
            } else if *finished {
                t.ok
            } else {
                t.accent
            };
            frame.render_widget(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(border_color))
                    .title(" Converting Audio to 44.1kHz 16-bit WAV ")
                    .style(Style::default().bg(t.surface)),
                popup,
            );

            let log_lines: Vec<Line> = logs
                .iter()
                .map(|l| Line::from(Span::styled(l.as_str(), Style::default().fg(t.fg))))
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
                .gauge_style(Style::default().fg(t.ok).bg(t.bg))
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
                    .style(Style::default().fg(t.fg)),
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
                t.err
            } else if *finished {
                t.ok
            } else {
                t.warn
            };

            frame.render_widget(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(border_color))
                    .title(format!(" {title} {phase_badge} "))
                    .style(Style::default().bg(t.surface)),
                popup,
            );

            let log_lines: Vec<Line> = logs
                .iter()
                .map(|l| Line::from(Span::styled(l.as_str(), Style::default().fg(t.fg))))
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
                .gauge_style(Style::default().fg(border_color).bg(t.bg))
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
                    .style(Style::default().fg(t.fg)),
                inner[2],
            );
        }

        Modal::Download { .. } => {}

        Modal::FormatUsb {
            devices,
            selected,
            label,
            loading,
            awaiting_confirm,
            formatting,
            error,
        } => {
            let popup = centered_rect(68, 56, area);
            frame.render_widget(Clear, popup);

            let border_color = if *awaiting_confirm { t.err } else { t.accent };
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color))
                .title(" Formatar Pendrive em exFAT (Confirmacao Obrigatoria) ")
                .style(Style::default().bg(t.surface));
            let inner = block.inner(popup);
            frame.render_widget(block, popup);

            let mut lines = Vec::new();
            lines.push(Line::from(Span::styled(
                "  Apenas dispositivos USB removiveis sao listados (discos do sistema sao bloqueados).",
                Style::default().fg(t.muted),
            )));
            lines.push(Line::from(Span::styled(
                format!("  Rotulo exFAT: {label}"),
                Style::default().fg(t.fg),
            )));
            lines.push(Line::from(""));

            if *loading {
                lines.push(Line::from(Span::styled(
                    "  Detectando pendrives USB removiveis...",
                    Style::default().fg(t.accent),
                )));
            } else if *formatting {
                lines.push(Line::from(Span::styled(
                    "  Formatando pendrive em exFAT... aguarde.",
                    Style::default().fg(t.warn).add_modifier(Modifier::BOLD),
                )));
            } else if devices.is_empty() {
                lines.push(Line::from(Span::styled(
                    "  Nenhum pendrive USB removivel detectado.",
                    Style::default().fg(t.warn),
                )));
            } else {
                for (idx, d) in devices.iter().enumerate() {
                    let marker = if idx == *selected { ">" } else { " " };
                    let mps = if d.mountpoints.is_empty() {
                        "desmontado".to_string()
                    } else {
                        d.mountpoints.join(", ")
                    };
                    let style = if idx == *selected {
                        Style::default().fg(t.accent).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(t.fg)
                    };
                    lines.push(Line::from(Span::styled(
                        format!(
                            "  {marker} {} — {} ({}, {}, {})",
                            d.device,
                            d.model,
                            d.size,
                            d.fstype.as_deref().unwrap_or("?"),
                            mps
                        ),
                        style,
                    )));
                }
            }

            if *awaiting_confirm && let Some(dev) = devices.get(*selected) {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    format!(
                        "  ATENCAO: TODOS OS DADOS EM {} ({} / {}) SERAO APAGADOS!",
                        dev.device, dev.model, dev.size
                    ),
                    Style::default().fg(t.err).add_modifier(Modifier::BOLD),
                )));
                lines.push(Line::from(Span::styled(
                    "  Pressione [Y] para confirmar formatacao em exFAT ou [N / Esc] para cancelar.",
                    Style::default().fg(t.warn),
                )));
            } else if !*loading && !*formatting {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "  [Up/Down] Selecionar  [Enter] Pedir confirmacao  [R] Atualizar  [Esc] Cancelar",
                    Style::default().fg(t.muted),
                )));
            }

            if let Some(err) = error {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    format!("  Erro: {err}"),
                    Style::default().fg(t.err),
                )));
            }

            frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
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
