use std::path::PathBuf;

use chevelle::cli::Cli;
use chevelle::core::splitter::{Disc, Track};
use chevelle::ui::app::{App, DiscBurnState, Modal};
use clap::Parser;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[test]
fn test_cli_parses_flags() {
    let cli = Cli::try_parse_from([
        "chevelle",
        "--device",
        "/dev/sr1",
        "--speed",
        "8",
        "--normalize",
        "--verify",
        "--no-cd-text",
        "/tmp",
    ])
    .unwrap();

    assert_eq!(cli.device.as_deref(), Some("/dev/sr1"));
    assert_eq!(cli.speed, Some(8));
    assert!(cli.normalize);
    assert!(cli.verify);
    assert!(cli.no_cd_text);
    assert_eq!(cli.dir, Some(PathBuf::from("/tmp")));
}

#[test]
fn test_resume_starts_from_failed_disc() {
    let cli = Cli::try_parse_from(["chevelle"]).unwrap();
    let mut app = App::new(cli);
    app.discs = vec![
        Disc::with_tracks(1, vec![Track::new("a.mp3", "a", 60.0).unwrap()]).unwrap(),
        Disc::with_tracks(2, vec![Track::new("b.mp3", "b", 60.0).unwrap()]).unwrap(),
        Disc::with_tracks(3, vec![Track::new("c.mp3", "c", 60.0).unwrap()]).unwrap(),
    ];
    app.disc_states.insert(1, DiscBurnState::Burned);
    app.disc_states.insert(2, DiscBurnState::Failed);
    app.failed_disc_id = Some(2);

    // Must resume from index 1 (CD 2), never restarting from CD 1.
    assert_eq!(app.resume_start_index(), 1);
}

#[test]
fn test_dry_run_confirmation_can_be_cancelled_safely() {
    let cli = Cli::try_parse_from(["chevelle"]).unwrap();
    let mut app = App::new(cli);
    app.discs = vec![Disc::with_tracks(1, vec![Track::new("a.mp3", "a", 60.0).unwrap()]).unwrap()];
    app.modal = Some(Modal::BurnSelect { selected: 1 });

    // Press Enter on BurnSelect -> must open DryRunConfirm (never burn immediately).
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(app.modal, Some(Modal::DryRunConfirm { .. })));

    // Press N -> cancels without starting wodim.
    app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    assert!(app.modal.is_none());
}
