use super::*;
use crate::core::{Build, github};
use ratatui::backend::TestBackend;

fn make_editor(path: &std::path::Path) -> Result<()> {
    std::fs::write(path, "editor")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

#[test]
fn navigate_and_filter() -> Result<()> {
    let tmp = tempfile::tempdir_in("target")?;
    let mut app = App::new(Paths {
        settings: Default::default(),
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("templates"),
        cwd: tmp.path().to_owned(),
    });
    app.releases = vec!["4.4-stable".into(), "4.5-stable".into()];
    app.update(Msg::Tab(Page::Available));
    let mut runtime = Ratcn::new()
        .focus(|a: &App| &a.focus, Msg::Focus)
        .modals(|a| &a.modals);
    let mut terminal = Terminal::new(TestBackend::new(100, 26))?;
    let mut press = |app: &mut App, key: KeyCode| {
        terminal
            .draw(|frame| ui::render(frame, app, &mut runtime, &mut Default::default()))
            .unwrap();
        let event = CtEvent::Key(event::KeyEvent::from(key));
        if let EventResult::Emit(msg) = runtime.handle_event(event, app) {
            app.update(msg);
        }
    };
    press(&mut app, KeyCode::Down);
    assert_eq!(app.selected(), Some("4.5-stable"));
    app.open(Modal::Filter);
    press(&mut app, KeyCode::Char('5'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.ids(), ["4.5-stable"]);
    app.open(Modal::Register);
    press(&mut app, KeyCode::Char('q'));
    assert_eq!(app.inputs[0].value(), "q");
    press(&mut app, KeyCode::Esc);
    assert!(app.modal.is_none());
    app.open(Modal::Delete);
    press(&mut app, KeyCode::Esc);
    assert!(app.modal.is_none());
    Ok(())
}

#[tokio::test]
async fn custom_build_lifecycle() -> Result<()> {
    use std::fs;
    let tmp = tempfile::tempdir_in("target")?;
    let dir = tmp.path().canonicalize()?;
    let binary = dir.join("editor");
    let templates = dir.join("exports");
    make_editor(&binary)?;
    fs::create_dir(&templates)?;
    let mut app = App::new(Paths {
        settings: Default::default(),
        root: dir.join("gdvm"),
        templates: dir.join("tpl"),
        cwd: dir.clone(),
    });
    app.key(KeyCode::Char('r'));
    for (i, value) in [
        "nightly",
        binary.to_str().unwrap(),
        templates.to_str().unwrap(),
    ]
    .into_iter()
    .enumerate()
    {
        app.update(Msg::Edit(i, InputState::new(value)));
    }
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    assert_eq!(app.selected(), Some("nightly"));
    for key in ['g', 'l', 'v'] {
        let action = app.key(KeyCode::Char(key));
        let job = if matches!(key, 'g' | 'l') {
            app.update(Msg::Accept)
        } else {
            action
        }
        .unwrap();
        run_job(&mut app, job).await;
    }
    assert_eq!(app.paths.global()?.as_deref(), Some("nightly"));
    assert_eq!(app.paths.local()?.as_deref(), Some("nightly"));
    assert_eq!(app.checks["nightly"], "Verified");
    fs::write(templates.join("new"), "changed")?;
    let job = app.key(KeyCode::Char('v')).unwrap();
    run_job(&mut app, job).await;
    assert_eq!(app.checks["nightly"], "Failed");
    assert!(app.activity[0].contains("mismatch"));
    assert!(app.notice.is_some());
    fs::remove_file(templates.join("new"))?;
    fs::write(&binary, "changed")?;
    assert!(
        crate::core::verifier::verify(
            &app.paths,
            app.builds[0].build.as_ref().unwrap(),
            |_, _, _| {}
        )
        .is_err()
    );
    app.key(KeyCode::Char('d'));
    app.update(Msg::Close);
    assert!(app.paths.load("nightly").is_ok());
    let inspect = app.key(KeyCode::Char('d')).unwrap();
    run_job(&mut app, inspect).await;
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    assert!(app.builds.is_empty() && app.global.is_none());
    assert!(templates.is_dir() && binary.is_file());
    Ok(())
}

#[test]
fn edition_and_text_filters_combine() -> Result<()> {
    let tmp = tempfile::tempdir_in("target")?;
    let mut app = App::new(Paths {
        settings: Default::default(),
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("tpl"),
        cwd: tmp.path().to_owned(),
    });
    assert!(matches!(
        app.key(KeyCode::Tab),
        Some(Job::Releases(Channel::Stable, false))
    ));
    app.finish(
        Job::Releases(Channel::Stable, false),
        Ok(Outcome::Releases(github::Catalog {
            sizes: Default::default(),
            notes: Default::default(),
            incomplete: false,
            ids: vec![
                "4.4-stable".into(),
                "4.4-stable-mono".into(),
                "4.5-stable-mono".into(),
            ],
            timestamp: SystemTime::now(),
            warning: None,
        })),
    );
    app.key(KeyCode::Char('m'));
    assert_eq!(app.ids(), ["4.4-stable"]);
    app.key(KeyCode::Char('m'));
    assert_eq!(app.ids().len(), 2);
    app.key(KeyCode::Char('/'));
    app.update(Msg::Edit(0, InputState::new("4.5")));
    app.update(Msg::Accept);
    assert_eq!(app.ids(), ["4.5-stable-mono"]);
    assert!(
        matches!(app.key(KeyCode::Char('i')),Some(Job::Preview{id,templates:false,..}) if id=="4.5-stable-mono")
    );
    app.update(Msg::Close);
    app.key(KeyCode::Esc);
    assert_eq!(app.ids().len(), 3);
    Ok(())
}

#[test]
fn settings_round_trip_and_global_preservation() -> Result<()> {
    let root = tempfile::tempdir_in("target")?;
    let home = root.path().canonicalize()?;
    let mut app = App::new(Paths {
        root: home.join(".gdvm"),
        templates: home.join("templates"),
        cwd: home.clone(),
        settings: Default::default(),
    });
    app.paths.set_global(Some("4.4-stable".into()))?;
    app.update(Msg::Tab(Page::Settings));
    let values = [
        home.join("builds"),
        home.join("cache"),
        home.join("exports"),
    ];
    for (i, value) in values.iter().enumerate() {
        app.update(Msg::Setting(
            i,
            InputState::new(value.display().to_string()),
        ));
    }
    app.update(Msg::Setting(3, InputState::new("sensitive-value")));
    app.key(KeyCode::Char('p'));
    app.key(KeyCode::Char('t'));
    app.key(KeyCode::Char('s'));
    assert_eq!(app.paths.global()?.as_deref(), Some("4.4-stable"));
    app.paths.set_global(None)?;
    let config: toml::Value = toml::from_str(&std::fs::read_to_string(
        app.paths.root.join("config.toml"),
    )?)?;
    assert_eq!(config["github_token"].as_str(), Some("sensitive-value"));
    assert_eq!(config["channel"].as_str(), Some("rc"));
    assert_eq!(config["theme"].as_str(), Some("nord"));
    let mut restored = app.paths.clone();
    restored.settings = config.try_into()?;
    let reopened = App::new(restored);
    assert_eq!(reopened.channel, Channel::Rc);
    assert_eq!(reopened.form.theme, ThemeChoice::Nord);
    assert_eq!(app.paths.versions(), values[0]);
    assert_eq!(app.paths.cache(), values[1]);
    assert_eq!(
        app.paths.folder("4.8-rc3-mono"),
        values[2].join("4.8.rc3.mono")
    );
    let mut runtime = Ratcn::new()
        .focus(|a: &App| &a.focus, Msg::Focus)
        .modals(|a| &a.modals);
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    for page in [Page::Settings, Page::Available, Page::Installed] {
        app.releases = vec!["4.5-rc3".into()];
        app.update(Msg::Tab(page));
        app.progress = Some(Progress::Bytes(35, Some(100)));
        terminal.draw(|f| ui::render(f, &app, &mut runtime, &mut Default::default()))?;
        let b = terminal.backend().buffer();
        let screen: String = b.content.iter().map(|cell| cell.symbol()).collect();
        assert!(!screen.contains("sensitive-value"));
        for text in ["Settings", "Releases", "q Quit"] {
            assert!(screen.contains(text), "{text} missing on {page:?}");
        }
        if page == Page::Settings {
            assert!(screen.contains("Theme") && screen.contains("Nord"));
            app.progress = None;
            app.update(Msg::Category(3));
            let downloads = compact(&app);
            assert!(
                downloads.contains("Clear cache")
                    && downloads.contains("Default channel")
                    && downloads.contains("RC")
            );
            app.update(Msg::Category(4));
            assert!(!compact(&app).contains("sensitive-value"));
        }
        if page == Page::Available {
            for text in ["Review install", "p RC", "4.5-rc3", "All editions"] {
                assert!(screen.contains(text), "{text}");
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn release_channels_are_exclusive() -> Result<()> {
    use std::fs;
    let tmp = tempfile::tempdir_in("target")?;
    let paths = Paths {
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("tpl"),
        cwd: tmp.path().to_owned(),
        settings: Default::default(),
    };
    fs::create_dir_all(paths.cache())?;
    for (source, tags) in [
        ("releases", vec!["4.4-stable", "4.5-dev1"]),
        (
            "pre-releases",
            vec!["4.4-stable", "4.5-rc1", "4.5-beta2", "4.5-dev1"],
        ),
    ] {
        let releases=tags.iter().map(|tag|serde_json::json!({"tag_name":tag,"assets":[{"name":github::filename(tag,false).unwrap(),"browser_download_url":"https://example.invalid"}]})).collect::<Vec<_>>();
        fs::write(
            paths.cache().join(format!("{source}.json")),
            serde_json::to_vec(&releases)?,
        )?;
    }
    let mut app = App::new(paths.clone());
    let (tx, _rx) = mpsc::channel(8);
    for (key, expected) in [
        (KeyCode::Tab, "4.4-stable"),
        (KeyCode::Char('p'), "4.5-rc1"),
        (KeyCode::Char('p'), "4.5-beta2"),
        (KeyCode::Char('p'), "4.5-dev1"),
        (KeyCode::Char('p'), "4.4-stable"),
    ] {
        let job = app.key(key).unwrap();
        app.begin(&job);
        let result = job.clone().run(paths.clone(), tx.clone()).await;
        app.finish(job, result);
        assert_eq!(app.ids(), [expected]);
        assert!(app.notice.is_none());
    }
    Ok(())
}

#[test]
fn launch_uses_selection_without_changing_preferences() -> Result<()> {
    let tmp = tempfile::tempdir_in("target")?;
    let root = tmp.path().canonicalize()?;
    let paths = Paths {
        settings: Default::default(),
        root: root.join("gdvm"),
        templates: root.join("templates"),
        cwd: root.join("project"),
    };
    let binary = root.join("editor");
    make_editor(&binary)?;
    for id in ["alternate", "default", "pinned"] {
        paths.register(id, &binary, None)?;
    }
    paths.select("default", false)?;
    assert_eq!(App::new(paths.clone()).selected(), Some("default"));
    paths.select("pinned", true)?;
    let mut app = App::new(paths.clone());
    assert_eq!(app.selected(), Some("pinned"));
    app.update(Msg::Move(0, 0));
    assert!(matches!(app.key(KeyCode::Enter), Some(Job::Launch(id)) if id == "alternate"));
    assert!(matches!(app.update(Msg::Action('o')), Some(Job::Launch(id)) if id == "alternate"));
    assert_eq!(paths.local()?.as_deref(), Some("pinned"));
    assert_eq!(paths.global()?.as_deref(), Some("default"));
    app.releases = vec!["new".into(), "pinned".into()];
    app.update(Msg::Tab(Page::Available));
    assert!(
        matches!(app.key(KeyCode::Enter), Some(Job::Preview{id,templates:false,..}) if id == "new")
    );
    app.update(Msg::Close);
    app.update(Msg::Move(1, 0));
    assert!(matches!(app.key(KeyCode::Enter), Some(Job::Launch(id)) if id == "pinned"));
    app.update(Msg::Tab(Page::Installed));
    // Startup prefers the pin. Returning to a tab restores its own selection.
    assert_eq!(app.selected(), Some("alternate"));
    assert_eq!(app.local.as_deref(), Some("pinned"));
    paths.register("4.4-stable", &binary, None)?;
    std::fs::write(paths.cwd.join(".godot-version"), "4.4")?;
    assert_eq!(App::new(paths.clone()).selected(), Some("4.4-stable"));
    paths.register("4.4", &binary, None)?;
    assert_eq!(App::new(paths.clone()).selected(), Some("4.4"));
    std::fs::remove_file(binary)?;
    assert!(paths.launch("pinned").is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn launches_editor_in_nearest_project_or_opens_project_manager() -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt};
    let tmp = tempfile::tempdir_in("target")?;
    let root = tmp.path().canonicalize()?;
    let project = root.join("my game");
    let child = project.join("scenes");
    fs::create_dir_all(&child)?;
    let paths = Paths {
        settings: Default::default(),
        root: root.join("gdvm"),
        templates: root.join("templates"),
        cwd: child.clone(),
    };
    let editor = root.join("test editor");
    fs::write(&editor, "#!/bin/sh\nprintf '%s' \"$@\" > args\n")?;
    fs::set_permissions(&editor, fs::Permissions::from_mode(0o755))?;
    paths.register("test", &editor, None)?;
    assert!(paths.launch("test")?.wait()?.success());
    assert_eq!(fs::read_to_string(child.join("args"))?, "--project-manager");
    fs::write(root.join("project.godot"), "")?;
    fs::write(project.join("project.godot"), "")?;
    assert!(paths.launch("test")?.wait()?.success());
    assert_eq!(fs::read_to_string(project.join("args"))?, "--editor");
    Ok(())
}

fn render_test(app: &App, runtime: &mut Ratcn<App, Msg>, width: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
    terminal
        .draw(|f| ui::render(f, app, runtime, &mut Default::default()))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(width as usize)
        .map(|row| row.iter().map(|c| c.symbol()).collect())
        .collect()
}

fn test_runtime() -> Ratcn<App, Msg> {
    Ratcn::new()
        .focus(|app: &App| &app.focus, Msg::Focus)
        .modals(|app| &app.modals)
}

#[test]
fn modal_focus_and_confirmation_keys() -> Result<()> {
    let tmp = tempfile::tempdir_in("target")?;
    let mut app = App::new(Paths {
        settings: Default::default(),
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("templates"),
        cwd: tmp.path().to_owned(),
    });
    let mut runtime = test_runtime();
    let mut press = |app: &mut App, code| {
        render_test(app, &mut runtime, 90);
        let mut key = event::KeyEvent::from(code);
        modal_navigation(app, &mut key);
        if let EventResult::Emit(msg) = runtime.handle_event(CtEvent::Key(key), app) {
            return app.update(msg);
        }
        None
    };
    app.open(Modal::Register);
    press(&mut app, KeyCode::Char('y'));
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Char('a'));
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('n'));
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('t'));
    assert_eq!(app.inputs.each_ref().map(|v| v.value()), ["ay", "n", "t"]);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::Char('2'));
    assert_eq!(app.inputs[0].value(), "ay2");
    press(&mut app, KeyCode::Esc);
    for modal in [Modal::Clear, Modal::Conflict, Modal::Delete] {
        app.open(modal);
        press(&mut app, KeyCode::Char('n'));
        assert!(app.modal.is_none());
        app.open(modal);
        assert!(press(&mut app, KeyCode::Enter).is_none());
        assert!(app.modal.is_none());
    }
    for confirm in [KeyCode::Char('y'), KeyCode::Enter] {
        app.open(Modal::Clear);
        if confirm == KeyCode::Enter {
            press(&mut app, KeyCode::Right);
        }
        assert!(matches!(press(&mut app, confirm), Some(Job::Clear(_))));
    }
    Ok(())
}

#[test]
fn terminal_theme_uses_the_full_viewport_and_previews_are_temporary() -> Result<()> {
    let tmp = tempfile::tempdir_in("target")?;
    let mut app = App::new(Paths {
        settings: Default::default(),
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("templates"),
        cwd: tmp.path().to_owned(),
    });
    let mut runtime = test_runtime();
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    for choice in ThemeChoice::ALL {
        app.update(Msg::Tab(Page::Settings));
        app.update(Msg::Theme(choice as usize));
        terminal.draw(|f| ui::render(f, &app, &mut runtime, &mut Default::default()))?;
        let b = terminal.backend().buffer();
        assert_eq!(b[(1, 0)].symbol(), "G");
        assert_eq!(
            b[(0, 2)].bg == ratatui::style::Color::Reset,
            choice == ThemeChoice::Terminal
        );
        assert_eq!(
            b.content.iter().any(|cell| cell.symbol() == "╭"),
            choice == ThemeChoice::Nord
        );
        app.update(Msg::Tab(Page::Installed));
        assert_eq!(app.theme(), choice);
        assert_eq!(app.paths.settings.theme, ThemeChoice::Terminal);
        assert_eq!(app.form.theme, choice);
    }
    app.key(KeyCode::Char('?'));
    assert!(
        render_test(&app, &mut runtime, 80)
            .iter()
            .any(|line| line.contains("Keyboard shortcuts"))
    );
    Ok(())
}

#[test]
fn release_rows_scroll_and_toasts_leave_the_inspector_visible() -> Result<()> {
    let tmp = tempfile::tempdir_in("target")?;
    let mut app = App::new(Paths {
        settings: Default::default(),
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("templates"),
        cwd: tmp.path().to_owned(),
    });
    app.releases = (0..25).map(|v| format!("4.{v}-stable-mono")).collect();
    app.update(Msg::Tab(Page::Available));
    let mut runtime = test_runtime();
    for width in [80, 108, 140] {
        let lines = render_test(&app, &mut runtime, width);
        assert!(lines[4].starts_with(" ┌ Releases "));
        assert!(lines[4].contains("┐ ┌ Selection "));
        assert!(lines[5].contains("/ Search"));
        let top = lines
            .iter()
            .position(|s| s.contains("▸") && s.contains("4.0 "))
            .unwrap();
        assert!(
            lines[top].contains("▸")
                && lines[top].contains(".NET")
                && lines[top].contains("Available")
        );
        assert!(lines[top + 1].contains("4.1 "));
        assert!(lines.iter().any(|s| s.contains('┃')));
    }
    for code in [KeyCode::PageDown, KeyCode::End] {
        render_test(&app, &mut runtime, 108);
        if let EventResult::Emit(msg) =
            runtime.handle_event(CtEvent::Key(event::KeyEvent::from(code)), &app)
        {
            app.update(msg);
        }
    }
    assert_eq!(app.row, 24);
    assert!(app.scroll > 0);
    app.report("Test notification".into(), true);
    let screen = render_test(&app, &mut runtime, 108);
    assert!(
        screen
            .iter()
            .any(|s| s.contains("▸") && s.contains("4.24 "))
    );
    assert!(screen.iter().any(|s| s.contains("Selection")));
    assert!(screen[22].contains("Test notification") && !screen[22].contains("│"));
    assert!(screen[23].contains("q Quit"));
    Ok(())
}

#[test]
fn hover_leaves_the_row_when_the_pointer_enters_the_inspector() -> Result<()> {
    use event::{KeyModifiers, MouseEvent, MouseEventKind};
    use ratatui::style::Modifier;
    let tmp = tempfile::tempdir_in("target")?;
    let mut app = App::new(Paths {
        settings: Default::default(),
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("templates"),
        cwd: tmp.path().to_owned(),
    });
    app.releases = vec!["4.5-stable".into(), "4.4-stable".into()];
    app.update(Msg::Tab(Page::Available));
    let mut runtime = test_runtime();
    let lines = render_test(&app, &mut runtime, 108);
    let row = lines.iter().position(|s| s.contains("4.4 ")).unwrap() as u16;
    let mut terminal = Terminal::new(TestBackend::new(108, 24))?;
    for (column, hovered) in [(5, true), (85, false), (5, true)] {
        runtime.handle_event(
            CtEvent::Mouse(MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }),
            &app,
        );
        terminal.draw(|f| ui::render(f, &app, &mut runtime, &mut Default::default()))?;
        let cell = &terminal.backend().buffer()[(5, row)];
        assert_eq!(
            cell.modifier.contains(Modifier::UNDERLINED),
            hovered,
            "column {column}"
        );
        assert_eq!(app.row, 0);
    }
    Ok(())
}

#[test]
fn table_mouse_and_keyboard_share_the_scrolled_selection() -> Result<()> {
    use event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let tmp = tempfile::tempdir_in("target")?;
    let mut app = App::new(Paths {
        settings: Default::default(),
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("templates"),
        cwd: tmp.path().to_owned(),
    });
    app.releases = (0..40).map(|n| format!("4.{n}-stable")).collect();
    app.update(Msg::Tab(Page::Available));
    let mut runtime = test_runtime();
    let lines = render_test(&app, &mut runtime, 108);
    let top = lines
        .iter()
        .position(|s| s.contains("▸") && s.contains("4.0 "))
        .unwrap() as u16;
    for kind in [
        MouseEventKind::ScrollDown,
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        render_test(&app, &mut runtime, 108);
        let mouse = MouseEvent {
            kind,
            column: 5,
            row: top + 2,
            modifiers: KeyModifiers::NONE,
        };
        if let EventResult::Emit(msg) = runtime.handle_event(CtEvent::Mouse(mouse), &app) {
            app.update(msg);
        }
        if kind == MouseEventKind::ScrollDown {
            assert_eq!(app.row, 3);
        }
    }
    assert_eq!(app.row, 2);
    Ok(())
}

fn fixture() -> Result<(tempfile::TempDir, Paths)> {
    let tmp = tempfile::tempdir_in("target")?;
    let home = tmp.path().canonicalize()?;
    let paths = Paths {
        root: home.join(".gdvm"),
        cwd: home.join("project"),
        settings: Default::default(),
        templates: home.join("templates"),
    };
    std::fs::create_dir_all(&paths.cwd)?;
    Ok((tmp, paths))
}

fn compact(app: &App) -> String {
    render_test(app, &mut test_runtime(), 80).join("\n")
}

async fn run_job(app: &mut App, job: Job) {
    let (tx, _rx) = mpsc::channel(32);
    app.begin(&job);
    let result = job.clone().run(app.paths.clone(), tx).await;
    app.finish(job, result);
}

#[tokio::test]
async fn registration_errors_keep_every_field_and_restore_focus() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let binary = paths.cwd.join("editor");
    let templates = paths.cwd.join("exports");
    let values = [
        "studio",
        binary.to_str().unwrap(),
        templates.to_str().unwrap(),
    ];
    let mut app = App::new(paths);
    app.key(KeyCode::Char('r'));
    app.inputs = values.map(InputState::new);
    for i in [1, 2] {
        let job = app.update(Msg::Accept).unwrap();
        run_job(&mut app, job).await;
        assert!(app.modal == Some(Modal::Register));
        assert_eq!(app.inputs.each_ref().map(InputState::value), values);
        assert!(app.focus.contains_path(["dialog", REGISTER_FIELDS[i]]));
        let screen = render_test(&app, &mut test_runtime(), 80);
        let row = screen
            .iter()
            .position(|line| line.contains(&format!("▶ {}", REGISTER_FIELDS[i])))
            .unwrap();
        assert!(screen[row + 2].contains("os error"));
        if i == 1 {
            std::fs::write(&binary, "test")?;
        } else {
            std::fs::create_dir(&templates)?;
        }
    }
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    assert!(app.modal.is_none());
    assert_eq!(app.selected(), Some("studio"));
    Ok(())
}

#[test]
fn settings_validation_discard_and_conflict_cancel() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let mut app = App::new(paths);
    app.update(Msg::Tab(Page::Settings));
    app.update(Msg::Setting(1, InputState::new("relative")));
    app.update(Msg::Setting(3, InputState::new("never-print-this")));
    app.key(KeyCode::Char('s'));
    let screen = compact(&app);
    assert!(app.focus.contains_path([settings::FIELDS[1]]));
    assert_eq!(app.form.fields[1].value(), "relative");
    assert_eq!(app.form.fields[3].value(), "never-print-this");
    assert!(!screen.contains("never-print-this"));
    for label in [
        "Unsaved changes",
        "▶ Download cache directory",
        "Use an absolute path",
        "d Discard",
    ] {
        assert!(screen.contains(label), "{label}\n{screen}");
    }
    app.update(Msg::Category(4));
    assert!(compact(&app).contains("plain text in config.toml"));
    app.update(Msg::Category(5));
    assert!(
        compact(&app)
            .lines()
            .any(|line| line.contains('▶') && line.contains("Enable godot shim command"))
    );
    app.form.command = true;
    app.conflict = Some("/usr/local/bin/godot".into());
    app.open(Modal::Conflict);
    let screen = compact(&app);
    assert!(screen.contains("/usr/local/bin/godot") && screen.contains("▶ [ Cancel ]"));
    app.update(Msg::Close);
    assert!(!app.form.command);
    assert!(app.form.dirty(&app.paths));
    app.key(KeyCode::Char('d'));
    assert!(!app.form.dirty(&app.paths) && app.form.error.is_none());
    assert_eq!(app.form.fields[3].value(), "");
    Ok(())
}

#[tokio::test]
async fn inherited_pin_and_fallback_survive_removal_and_unpin() -> Result<()> {
    use std::fs;
    let (_tmp, mut paths) = fixture()?;
    let editor = paths.cwd.join("editor");
    make_editor(&editor)?;
    paths.register("studio-nightly-mono", &editor, None)?;
    paths.register("4.8", &editor, None)?;
    paths.select("studio-nightly-mono", true)?;
    paths.select("studio-nightly-mono", false)?;
    paths.cwd = paths.cwd.join("scenes");
    fs::create_dir(&paths.cwd)?;
    let mut app = App::new(paths);
    std::fs::create_dir(app.paths.cwd.join("nested"))?;
    std::fs::write(
        app.paths.cwd.join("nested/.godot-version"),
        "studio-nightly-mono",
    )?;
    let inspect = app.key(KeyCode::Char('d')).unwrap();
    run_job(&mut app, inspect).await;
    assert_eq!(app.references.as_ref().unwrap().files.len(), 2);
    let screen = compact(&app);
    for text in [
        "Unregister custom editor",
        "Global Default: will be cleared",
        "pins will remain",
        "▶ [ Cancel ]",
        "manifest.json",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    app.notice = None;
    let screen = compact(&app);
    for text in [
        &app.paths.display_path(&app.paths.cwd),
        "cwd pin  studio-nightly-mono (MISSING)",
        "from ~/project",
        "[r] Register again",
        "Godot 4.8",
        "Fallback · cwd pin missing",
        "Not installed",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    assert!(
        app.commands()
            .iter()
            .any(|c| c.key == 'u' && c.reason.is_some())
    );
    app.key(KeyCode::Char('r'));
    assert_eq!(app.inputs[0].value(), "studio-nightly-mono");
    app.update(Msg::Close);
    app.key(KeyCode::Char('P'));
    assert!(
        compact(&app).contains("Full paths") && compact(&app).contains("SHA-512 · Local baseline")
    );
    app.update(Msg::Close);
    app.key(KeyCode::Char('l'));
    assert!(
        compact(&app).contains(
            &PathBuf::from("scenes")
                .join(".godot-version")
                .display()
                .to_string()
        )
    );
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    assert!(
        app.can_unpin()
            && app
                .commands()
                .iter()
                .any(|c| c.key == 'u' && c.reason.is_none())
    );
    app.key(KeyCode::Char('u'));
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    assert!(app.missing_pin() && !app.can_unpin());
    assert!(editor.exists());
    Ok(())
}

#[test]
fn failed_catalog_is_distinct_from_empty_and_filters_are_per_tab() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let mut app = App::new(paths);
    assert!(!compact(&app).contains("Available Releases (0)"));
    let job = app.key(KeyCode::Tab).unwrap();
    app.finish(job, Err(anyhow::anyhow!("offline")));
    app.notice = None;
    let screen = compact(&app);
    assert!(screen.contains("Couldn't load releases · [f] Retry · [a] Activity details"));
    assert!(!screen.contains("No releases found"));
    assert!(app.activity[0].contains("offline"));
    let retry = app.key(KeyCode::Char('f')).unwrap();
    assert!(matches!(retry, Job::Releases(_, true)));
    app.finish(
        retry,
        Ok(Outcome::Releases(github::Catalog {
            sizes: Default::default(),
            notes: Default::default(),
            incomplete: false,
            ids: vec!["4.8-stable".into(), "4.7-stable".into()],
            timestamp: SystemTime::now() - Duration::from_secs(7200),
            warning: Some("offline".into()),
        })),
    );
    app.filter_mut().query = "4.7".into();
    let screen = compact(&app);
    assert!(screen.contains("Cache: 2h old") && screen.contains("Showing 1 of 2"));
    app.update(Msg::Tab(Page::Installed));
    assert!(app.filter().query.is_empty());
    app.update(Msg::Tab(Page::Available));
    assert_eq!(app.ids(), ["4.7-stable"]);
    app.clear_filters();
    app.finish(
        Job::Releases(Channel::Stable, true),
        Ok(Outcome::Releases(github::Catalog {
            sizes: Default::default(),
            notes: Default::default(),
            incomplete: false,
            ids: vec![],
            timestamp: SystemTime::now(),
            warning: None,
        })),
    );
    assert!(compact(&app).contains("No releases found"));
    Ok(())
}

#[tokio::test]
async fn downloads_preview_space_and_busy_stages_replace_actions() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let id = "4.8-stable";
    let assets = [false, true].map(|templates| {
        serde_json::json!({
            "name": github::filename(id, templates).unwrap(),
            "size": 1572864,
            "browser_download_url": "https://example.invalid"
        })
    });
    crate::core::paths::save(
        &paths.cache().join(format!("{id}.json")),
        serde_json::json!({"tag_name":id,"assets":assets}).to_string(),
    )?;
    let mut app = App::new(paths);
    app.releases = vec![id.into()];
    app.update(Msg::Tab(Page::Available));
    for templates in [false, true] {
        if templates {
            let binary = app.paths.cwd.join("editor");
            make_editor(&binary)?;
            app.paths.register(id, &binary, None)?;
            app.refresh();
            app.builds[0].build.as_mut().unwrap().custom = false;
        }
        let preview = app
            .key(KeyCode::Char(if templates { 't' } else { 'i' }))
            .unwrap();
        run_job(&mut app, preview).await;
        assert!(compact(&app).contains("Total download  1.5 MiB"));
        app.update(Msg::DialogAction('P'));
        let screen = compact(&app);
        for text in [
            "Total download           1.5 MiB",
            "Cache space available",
            " free",
            "Esc  Cancel",
        ] {
            assert!(screen.contains(text), "{text}\n{screen}");
        }
        if templates {
            assert!(screen.contains("Adopt only an exact match"));
        }
        assert!(!app.paths.downloads().exists());
        app.update(Msg::Accept);
        assert!(app.downloads.using(id));
        let item = app.downloads.items.last_mut().unwrap();
        item.state = downloads::State::Active;
        for (phase, label) in [
            (Progress::Bytes(10, Some(20)), "Downloading"),
            (Progress::Extract(10, 20), "Extracting"),
            (Progress::Hash("editor".into(), 10, 20), "Verifying"),
        ] {
            app.downloads.items.last_mut().unwrap().progress = Some(phase);
            let screen = compact(&app);
            assert_eq!(
                screen.matches(&format!("{label} 50%")).count(),
                1,
                "{screen}"
            );
            assert_eq!(screen.matches("50%").count(), 1);
            assert!(screen.contains("q Quit"));
            assert!(app.key(KeyCode::Char('d')).is_none() && app.modal.is_none());
        }
        app.downloads.items.clear();
    }
    Ok(())
}

#[tokio::test]
async fn enter_preserves_managed_files_default_and_archives() -> Result<()> {
    use std::fs;
    let (_tmp, paths) = fixture()?;
    let id = "4.8-stable";
    let dir = paths.versions().join(id);
    let binary = dir.join("engine/editor");
    fs::create_dir_all(binary.parent().unwrap())?;
    make_editor(&binary)?;
    Build {
        installed_at: None,
        id: id.into(),
        binary: binary.clone(),
        custom: false,
        templates: paths.folder(id),
        engine: crate::core::Receipt {
            archive: None,
            installed: String::new(),
            sha512: String::new(),
        },
        template_files: None,
        template_receipt: None,
    }
    .write(&dir)?;
    paths.select(id, false)?;
    fs::write(paths.cwd.join(".godot-version"), "4.8")?;
    fs::create_dir_all(paths.downloads())?;
    let name = github::filename(id, false)?;
    let zip = paths.downloads().join(&name);
    fs::File::create(&zip)?.set_len(1 << 20)?;
    fs::write(
        paths.cache().join(format!("{id}-SHA512-SUMS.txt")),
        format!("{}  {name}", crate::core::verifier::file(&zip)?),
    )?;
    fs::write(paths.downloads().join("unrelated.zip"), "unused")?;
    let mut app = App::new(paths);
    let mut runtime = test_runtime();
    for (key, expected) in [
        ('d', "Delete managed editor"),
        ('c', "Clear download cache"),
    ] {
        if let Some(job) = app.key(KeyCode::Char(key)) {
            run_job(&mut app, job).await;
        }
        let screen = render_test(&app, &mut runtime, 80).join("\n");
        assert!(
            screen.contains(expected) && screen.contains("▶ [ Cancel ]"),
            "{screen}"
        );
        if key == 'd' {
            assert_eq!(screen.matches(expected).count(), 2);
            assert!(
                screen.contains("Global Default: will be cleared")
                    && screen.contains("pins will remain")
            );
        } else {
            assert!(screen.contains("1.0 MiB (1048576 bytes)"));
        }
        let key = CtEvent::Key(event::KeyEvent::from(KeyCode::Enter));
        let EventResult::Emit(msg) = runtime.handle_event(key, &app) else {
            panic!("Enter did not activate Cancel")
        };
        assert!(app.update(msg).is_none() && app.modal.is_none());
    }
    assert!(binary.exists() && zip.exists());
    assert_eq!(app.paths.global()?.as_deref(), Some(id));
    Ok(())
}

#[test]
fn cached_pin_recovery_requires_a_matching_build_and_edition() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let id = "4.8-stable";
    let pin = paths.cwd.join(".godot-version");
    let catalog = serde_json::json!([{"tag_name":id,"assets":[{
        "name":github::filename(id,false)?,
        "browser_download_url":"https://example.invalid"
    }]}]);
    crate::core::paths::save(&paths.cache().join("releases.json"), catalog.to_string())?;
    std::fs::write(&pin, id)?;
    let mut app = App::new(paths);
    assert!(compact(&app).contains("Matching build in Available Releases"));
    std::fs::write(&pin, format!("{id}-mono"))?;
    app.refresh();
    assert!(compact(&app).contains("[r] Register again"));
    Ok(())
}

#[test]
fn clipped_input_marks_both_edges_and_full_paths_scroll() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let mut app = App::new(paths);
    let mut runtime = test_runtime();
    app.open(Modal::Register);
    app.inputs[1] = InputState::new(format!("/root/{}/editor", "long-path/".repeat(15)));
    app.focus = FocusState::intent(["dialog", REGISTER_FIELDS[1]]);
    for _ in 0..76 {
        render_test(&app, &mut runtime, 80);
        let event = CtEvent::Key(event::KeyEvent::from(KeyCode::Left));
        if let EventResult::Emit(msg) = runtime.handle_event(event, &app) {
            app.update(msg);
        }
    }
    let view = compact(&app);
    assert!(
        view.lines().any(|row| row.matches('…').count() == 2),
        "{view}"
    );
    app.focus = FocusState::intent(["dialog", REGISTER_FIELDS[2]]);
    let view = compact(&app);
    assert!(
        view.lines()
            .any(|row| row.contains("/root/") && row.contains("…") && row.contains("/editor")),
        "{view}"
    );
    app.update(Msg::Close);
    app.conflict = Some(format!("/root/{}/godot", "long-path/".repeat(80)).into());
    app.open(Modal::Conflict);
    for _ in 0..16 {
        render_test(&app, &mut runtime, 80);
        let event = CtEvent::Key(event::KeyEvent::from(KeyCode::Down));
        if let EventResult::Emit(msg) = runtime.handle_event(event, &app) {
            app.update(msg);
        }
    }
    assert!(compact(&app).contains("/godot"));
    Ok(())
}

fn managed(paths: &Paths, id: &str) -> Result<Build> {
    use crate::core::{Receipt, verifier};
    let dir = paths.versions().join(id);
    let engine = dir.join("engine");
    std::fs::create_dir_all(&engine)?;
    let binary = engine.join("editor");
    make_editor(&binary)?;
    let build = Build {
        installed_at: None,
        id: id.into(),
        binary,
        templates: paths.folder(id),
        custom: false,
        engine: Receipt {
            archive: Some(github::filename(id, false)?),
            sha512: String::new(),
            installed: verifier::tree(&engine)?,
        },
        template_files: None,
        template_receipt: None,
    };
    build.write(&dir)?;
    Ok(build)
}

#[tokio::test]
async fn broken_manifest_is_local_and_recoverable() -> Result<()> {
    use std::fs;
    let (_tmp, paths) = fixture()?;
    let id = "4.9-stable";
    let build = managed(&paths, id)?;
    let dir = paths.versions().join(id);
    let manifest = dir.join("manifest.json");
    let other = managed(&paths, "4.10-stable")?;
    managed(&paths, "4.9-stable-mono")?;
    paths.register("studio-stable", &other.binary, None)?;
    paths.register("1.0-stable", &other.binary, None)?;
    fs::create_dir(paths.versions().join("unrelated"))?;
    fs::create_dir(paths.versions().join("partial"))?;
    build.write(&paths.versions().join(".staging"))?;
    paths.select(id, false)?;
    paths.select(id, true)?;
    let mut app = App::new(paths.clone());
    assert_eq!(
        app.ids(),
        [
            "4.9-stable",
            "4.9-stable-mono",
            "4.10-stable",
            "1.0-stable",
            "studio-stable"
        ]
    );
    let unrelated = dir.join("keep");
    fs::write(&unrelated, "mine")?;
    for bad in [
        "".into(),
        "{".into(),
        "{}".into(),
        serde_json::to_string(&other)?,
        serde_json::to_string(&Build {
            binary: other.binary.clone(),
            ..build.clone()
        })?,
        serde_json::to_string(&Build {
            binary: dir.join("engine/../keep"),
            ..build.clone()
        })?,
    ] {
        fs::write(&manifest, bad)?;
        let refresh = app.key(KeyCode::Char('f')).unwrap();
        run_job(&mut app, refresh).await;
        assert_eq!(app.ids().len(), 5);
        assert!(app.broken_pin() && app.missing_pin());
        assert_eq!(app.selected(), Some(id));
        let screen = compact(&app);
        assert!(
            screen.contains("Bad manifest") && screen.contains("unavailable"),
            "{screen}"
        );
        assert!(!screen.contains("[Enter] Launch"));
        for key in ['o', 'i', 'g', 'l', 't', 'd', 'v'] {
            assert!(app.key(KeyCode::Char(key)).is_none() && app.modal.is_none());
        }
        app.key(KeyCode::Char('P'));
        assert!(compact(&app).contains("manifest.json"));
        app.update(Msg::Close);
        assert!(
            app.activity
                .iter()
                .any(|line| line.contains("manifest.json"))
        );
        assert!(paths.launch(id).is_err() && paths.select(id, false).is_err());
        assert!(paths.remove(id).is_err() && unrelated.is_file() && other.binary.is_file());
        let mut reopened = App::new(paths.clone());
        assert_eq!(reopened.selected(), Some("4.9-stable-mono"));
        assert!(matches!(reopened.key(KeyCode::Enter), Some(Job::Launch(_))));
    }
    fs::remove_file(&manifest)?;
    fs::create_dir(&manifest)?;
    assert!(paths.list()?[0].problem.is_some());
    fs::remove_dir(&manifest)?;
    build.write(&dir)?;
    run_job(&mut app, Job::Refresh).await;
    assert!(!app.missing_pin() && app.entry(id).unwrap().problem.is_none());
    assert!(paths.remove(id).is_err() && unrelated.is_file());
    fs::remove_file(unrelated)?;
    fs::remove_file(build.binary)?;
    let app = App::new(paths.clone());
    assert_eq!(
        app.entry(id).unwrap().problem.as_ref().unwrap().label,
        "Missing editor"
    );
    assert!(paths.select(id, false).is_err());
    paths.remove(id)?;
    assert!(paths.global()?.is_none() && other.binary.is_file());
    assert_eq!(paths.local()?.as_deref(), Some(id));
    Ok(())
}

#[test]
fn custom_missing_editor_and_inaccessible_library() -> Result<()> {
    let (_tmp, mut paths) = fixture()?;
    let exe = paths.cwd.join("external");
    make_editor(&exe)?;
    paths.register("local", &exe, None)?;
    std::fs::remove_file(&exe)?;
    let mut app = App::new(paths.clone());
    assert!(compact(&app).contains("Missing editor"));
    assert!(app.key(KeyCode::Enter).is_none());
    assert!(matches!(
        app.key(KeyCode::Char('d')),
        Some(Job::InspectRemoval { .. })
    ));
    paths.remove("local")?;
    make_editor(&exe)?;
    paths.settings.versions_dir = Some(exe);
    assert!(paths.list().is_err());
    let app = App::new(paths);
    assert!(
        app.notice
            .unwrap()
            .message
            .contains("Could not refresh builds")
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_and_unreadable_manifests_never_grant_ownership() -> Result<()> {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    let (_tmp, paths) = fixture()?;
    let healthy = managed(&paths, "4.3-stable")?;
    let bad = managed(&paths, "4.4-stable")?;
    let dir = paths.versions().join(&bad.id);
    let file = dir.join("manifest.json");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000))?;
    if fs::read(&file).is_err() {
        assert_eq!(
            paths.list()?[1].problem.as_ref().unwrap().label,
            "Unavailable"
        );
        assert!(paths.remove(&bad.id).is_err());
    }
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600))?;
    let external = paths.cwd.join("external");
    fs::rename(&dir, &external)?;
    symlink(&external, &dir)?;
    assert!(paths.remove(&bad.id).is_err());
    fs::remove_file(&dir)?;
    fs::create_dir(&dir)?;
    symlink(external.join("manifest.json"), &file)?;
    assert!(paths.list()?[1].problem.is_some());
    assert!(paths.remove(&bad.id).is_err());
    assert!(external.join("manifest.json").is_file() && healthy.binary.exists());
    Ok(())
}

#[tokio::test]
async fn pin_recovery_only_installs_a_confirmed_exact_match() -> Result<()> {
    let (_tmp, mut paths) = fixture()?;
    let pin = paths.cwd.join(".godot-version");
    std::fs::write(&pin, "4.4.1")?;
    paths.cwd = paths.cwd.join("child");
    std::fs::create_dir(&paths.cwd)?;
    let id = "4.4.1-stable";
    let mut app = App::new(paths.clone());
    assert!(!app.can_unpin() && app.missing_pin() && !app.missing_custom());
    assert!(compact(&app).contains("[k] Check pinned release"));
    app.channel = Channel::Beta;
    app.releases = vec!["4.9-beta1".into()];
    for error in ["offline", "timeout", "429 rate limit"] {
        let job = app.key(KeyCode::Char('k')).unwrap();
        assert!(matches!(&job,Job::Lookup(tag) if tag==id));
        app.begin(&job);
        assert!(compact(&app).contains("Checking pinned release"));
        app.finish(job, Err(anyhow::anyhow!(error)));
        assert!(compact(&app).contains("[k] Retry") && !app.missing_custom());
        assert!(app.activity[0].contains(error));
    }
    for (state, label) in [
        (PinState::Unavailable, "No platform/edition asset"),
        (PinState::NotFound, "Tag not found"),
    ] {
        let job = app.key(KeyCode::Char('k')).unwrap();
        app.finish(job, Ok(Outcome::Pin(state)));
        assert!(compact(&app).contains(label));
        app.key(KeyCode::Char('r'));
        assert_eq!(app.inputs[0].value(), "4.4.1");
        app.update(Msg::Close);
    }
    let job = app.key(KeyCode::Char('k')).unwrap();
    app.finish(job, Ok(Outcome::Pin(PinState::Official)));
    assert!(compact(&app).contains("[k] Install pin"));
    let job = app.update(Msg::Action('k')).unwrap();
    assert!(matches!(&job,Job::Preview{id:tag,templates:false,..} if tag==id));
    assert!(app.pending_confirmation() && app.update(Msg::Accept).is_none());
    crate::core::paths::save(&paths.cache().join(format!("{id}.json")),serde_json::json!({
        "tag_name":id,"assets":[{"name":github::filename(id,false)?,"size":123,"browser_download_url":"https://example.invalid"}]
    }).to_string())?;
    run_job(&mut app, job).await;
    assert!(compact(&app).contains("Esc  Cancel"));
    assert!(app.update(Msg::Accept).is_none());
    assert!(app.downloads.using(id));
    assert_eq!(std::fs::read_to_string(pin)?, "4.4.1");
    assert!(paths.global()?.is_none() && paths.list()?.is_empty());
    Ok(())
}

#[test]
fn partial_catalog_is_searchable_and_marked() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let mut app = App::new(paths);
    let job = app.key(KeyCode::Tab).unwrap();
    app.finish(
        job,
        Ok(Outcome::Releases(github::Catalog {
            sizes: Default::default(),
            notes: Default::default(),
            ids: vec!["4.9-stable".into(), "4.4-stable-mono".into()],
            timestamp: SystemTime::now(),
            incomplete: true,
            warning: Some("page 3 · 429".into()),
        })),
    );
    app.filter_mut().query = "4.4".into();
    let screen = compact(&app);
    assert!(screen.contains("Incomplete catalog") && screen.contains("4.4-stable"));
    assert!(app.activity[0].contains("page 3"));
    assert!(matches!(
        app.key(KeyCode::Char('f')),
        Some(Job::Releases(_, true))
    ));
    Ok(())
}

#[tokio::test]
async fn template_state_verification_and_mouse_recovery() -> Result<()> {
    use crate::core::{Receipt, verifier};
    use event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use std::fs;
    let (_tmp, paths) = fixture()?;
    let id = "4.4-stable-mono";
    let mut build = managed(&paths, id)?;
    let dir = &build.templates;
    let status = || TemplateStatus::inspect(&build);
    assert_eq!(status(), TemplateStatus::Missing);
    fs::create_dir_all(dir)?;
    assert_eq!(status(), TemplateStatus::Incomplete);
    let version = dir.join("version.txt");
    let unrelated = dir.join("notes");
    fs::write(&unrelated, "keep")?;
    assert_eq!(status(), TemplateStatus::Incomplete);
    fs::remove_file(unrelated)?;
    fs::write(&version, "4.4.stable.mono")?;
    assert_eq!(status(), TemplateStatus::Incomplete);
    let file = dir.join("windows_release_x86_64.exe");
    fs::write(&file, "original")?;
    assert_eq!(status(), TemplateStatus::Incomplete);
    fs::write(dir.join("windows_debug_x86_64.exe"), "original")?;
    fs::write(&version, "4.4.stable")?;
    assert_eq!(status(), TemplateStatus::WrongVersion);
    fs::write(&version, "4.4.stable.mono\n")?;
    assert_eq!(status(), TemplateStatus::Unmanaged);
    let mut app = App::new(paths.clone());
    assert!(
        compact(&app)
            .lines()
            .any(|l| l.contains("Templates") && l.contains("Unmanaged"))
    );
    assert!(matches!(
        app.key(KeyCode::Char('t')),
        Some(Job::Preview {
            templates: true,
            ..
        })
    ));
    app.update(Msg::Close);
    build.template_receipt = Some(Receipt {
        archive: None,
        installed: verifier::tree(dir)?,
        sha512: String::new(),
    });
    build.write(&paths.versions().join(id))?;
    app.refresh();
    assert_eq!(app.templates(id), TemplateStatus::Installed);
    // A same-length change requires explicit verification.
    fs::write(&file, "modified")?;
    assert_eq!(TemplateStatus::inspect(&build), TemplateStatus::Installed);
    run_job(&mut app, Job::Verify(id.into())).await;
    assert_eq!(app.templates(id), TemplateStatus::Damaged);
    app.releases = vec![id.into()];
    for page in [Page::Installed, Page::Available] {
        app.update(Msg::Tab(page));
        for theme in ThemeChoice::ALL {
            app.form.theme = theme;
            let screen = compact(&app);
            assert!(
                screen
                    .lines()
                    .any(|l| l.contains("Templates") && l.contains("Damaged"))
                    && screen.contains("Verification failed"),
                "{screen}"
            );
        }
        let mut runtime = test_runtime();
        let lines = render_test(&app, &mut runtime, 120);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Templates") && l.contains("Damaged"))
        );
        let row = lines
            .iter()
            .position(|l| l.contains("Compare templates"))
            .unwrap() as u16;
        let mut clicked = None;
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            let event = CtEvent::Mouse(MouseEvent {
                kind,
                column: 86,
                row,
                modifiers: KeyModifiers::NONE,
            });
            if let EventResult::Emit(msg) = runtime.handle_event(event, &app) {
                clicked = app.update(msg);
            }
        }
        assert!(matches!(
            clicked,
            Some(Job::Preview {
                templates: true,
                ..
            })
        ));
        app.update(Msg::Close);
    }
    fs::write(&file, "original")?;
    run_job(&mut app, Job::Verify(id.into())).await;
    assert_eq!(app.templates(id), TemplateStatus::Installed);
    fs::rename(dir, paths.cwd.join("saved"))?;
    fs::write(dir, "not a directory")?;
    assert_eq!(TemplateStatus::inspect(&build), TemplateStatus::Unavailable);
    paths.register("studio", &build.binary, Some(&paths.cwd.join("saved")))?;
    assert_eq!(
        TemplateStatus::inspect(&paths.load("studio")?),
        TemplateStatus::Custom
    );
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn independent_editor_lifecycles_report_errors_without_blocking() -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt};
    let (_tmp, mut paths) = fixture()?;
    paths.settings.github_token = Some("secret-fixture".into());
    for (id, script) in [
        ("fast", "exit 18"),
        (
            "verbose",
            "head -c 3000000 /dev/zero; head -c 3000000 /dev/zero >&2; echo 'secret-fixture: missing library' >&2; exit 23",
        ),
        ("normal", "exit 0"),
        ("slow", "while [ ! -f done ]; do sleep 0.05; done"),
    ] {
        let editor = paths.cwd.join(id);
        make_editor(&editor)?;
        fs::write(&editor, format!("#!/bin/sh\n{script}\n"))?;
        paths.register(id, &editor, None)?;
    }
    let mut app = App::new(paths.clone());
    for id in ["slow", "slow", "normal", "fast", "verbose"] {
        run_job(&mut app, Job::Launch(id.into())).await;
        assert!(app.notice.is_none() && app.progress.is_none());
    }
    assert_eq!(app.editors.len(), 5);
    app.key(KeyCode::Char('?'));
    assert!(compact(&app).contains("Keyboard shortcuts"));
    app.update(Msg::Close);
    let start = Instant::now();
    while app.editors.len() > 2 && start.elapsed() < Duration::from_secs(5) {
        app.poll_editors();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    fs::write(paths.cwd.join("done"), "")?;
    assert_eq!(app.editors.len(), 2);
    assert!(app.notice.as_ref().unwrap().error);
    let history = app.activity.iter().cloned().collect::<Vec<_>>().join("\n");
    for text in [
        "fast failed during startup",
        "18",
        "verbose failed during startup",
        "23",
        "missing library",
        "normal exited normally",
        "[redacted]",
        paths.cwd.to_str().unwrap(),
    ] {
        assert!(history.contains(text), "{text} · {history}");
    }
    assert!(!history.contains("secret-fixture") && history.len() < 4096);
    while !app.editors.is_empty() && start.elapsed() < Duration::from_secs(6) {
        app.poll_editors();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(app.editors.is_empty());
    let binary = paths.cwd.join("normal");
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o600))?;
    assert!(paths.select("normal", false).is_err());
    run_job(&mut app, Job::Launch("normal".into())).await;
    assert!(app.activity[0].contains("permission"));
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))?;
    fs::write(&binary, "#!/nonexistent/gdvm-interpreter\n")?;
    run_job(&mut app, Job::Launch("normal".into())).await;
    assert!(app.activity[0].contains("Could not start"));
    fs::remove_file(binary)?;
    run_job(&mut app, Job::Launch("normal".into())).await;
    assert!(app.activity[0].contains("Cannot start normal"));
    Ok(())
}

#[test]
fn pin_buttons_and_explicit_fallback_keep_the_original_preferences() -> Result<()> {
    use event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let (_tmp, paths) = fixture()?;
    let editor = managed(&paths, "4.4-stable")?;
    paths.select(&editor.id, false)?;
    let missing = "4.2-rc10-mono";
    let pin = paths.cwd.join(".godot-version");
    std::fs::write(&pin, missing)?;
    let mut app = App::new(paths.clone());
    assert!(app.missing_pin() && !app.missing_custom());
    assert!(compact(&app).contains("Fallback · cwd pin missing"));
    assert!(matches!(app.key(KeyCode::Enter),Some(Job::Launch(id)) if id==editor.id));
    let mut runtime = test_runtime();
    for (column, lookup) in [(7, true), (48, false)] {
        let mut action = None;
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            render_test(&app, &mut runtime, 80);
            let event = CtEvent::Mouse(MouseEvent {
                kind,
                column,
                row: 3,
                modifiers: KeyModifiers::NONE,
            });
            if let EventResult::Emit(msg) = runtime.handle_event(event, &app) {
                action = app.update(msg);
            }
        }
        if lookup {
            assert!(matches!(action,Some(Job::Lookup(id)) if id==missing));
        } else {
            assert!(app.modal == Some(Modal::Register));
            assert_eq!(app.inputs[0].value(), missing);
        }
    }
    assert_eq!(paths.global()?.as_deref(), Some("4.4-stable"));
    assert_eq!(paths.local()?.as_deref(), Some(missing));
    app.update(Msg::Close);
    std::fs::write(pin, "../invalid")?;
    app.refresh();
    assert_eq!(app.selected(), Some("4.4-stable"));
    assert!(app.activity[0].contains("project pin"));
    Ok(())
}

async fn scan(app: &mut App) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while app.projects.scanning() {
            app.poll_projects().await;
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

fn project_at(paths: &Paths, name: &str, pin: &str) -> Result<PathBuf> {
    let dir = paths.root.parent().unwrap().join("Games").join(name);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("project.godot"),
        format!(
            "[application]\nconfig/name=\"{name}\"\nconfig/features=PackedStringArray(\"4.5\")"
        ),
    )?;
    if !pin.is_empty() {
        std::fs::write(dir.join(".godot-version"), pin)?
    }
    Ok(dir)
}

#[tokio::test]
async fn manual_registration_override_restart_unpin_and_relocate() -> Result<()> {
    use std::fs;
    let (_tmp, mut paths) = fixture()?;
    paths.settings.discovery.godot = false;
    let dir = project_at(&paths, "Glacier Ω", "")?;
    let parent = dir.parent().unwrap().join(".godot-version");
    fs::write(&parent, "4.4")?;
    managed(&paths, "4.5.1-stable")?;
    let mut app = App::new(paths.clone());
    app.update(Msg::Tab(Page::Projects));
    app.key(KeyCode::Char('r'));
    assert!(compact(&app).contains("Register project"));
    app.inputs[0] = InputState::new(dir.join("project.godot").display().to_string());
    let check = app.update(Msg::Accept).unwrap();
    run_job(&mut app, check).await;
    assert!(compact(&app).contains("Inherited pin"));
    app.update(Msg::Accept);
    scan(&mut app).await;
    app.key(KeyCode::Char('l'));
    assert!(compact(&app).contains("Change project engine"));
    app.update(Msg::Accept);
    assert!(compact(&app).contains("Overrides the inherited pin"));
    let write = app.update(Msg::Accept).unwrap();
    run_job(&mut app, write).await;
    assert_eq!(fs::read_to_string(&parent)?, "4.4");
    assert!(paths.local()?.is_none());
    let mut app = App::new(paths.clone());
    scan(&mut app).await;
    app.update(Msg::Tab(Page::Projects));
    assert_eq!(
        app.selected_project().unwrap().engine(None),
        Some("4.5.1-stable")
    );
    app.key(KeyCode::Char('u'));
    assert!(compact(&app).contains("Inherited pin · 4.4-stable"));
    let unpin = app.update(Msg::Accept).unwrap();
    run_job(&mut app, unpin).await;
    scan(&mut app).await;
    assert_eq!(
        app.selected_project().unwrap().engine(None),
        Some("4.4-stable")
    );
    app.key(KeyCode::Char('u'));
    assert!(app.modal.is_none());
    let moved = dir.with_file_name("moved");
    fs::rename(&dir, &moved)?;
    app.projects.refresh(true);
    scan(&mut app).await;
    assert!(compact(&app).contains("Missing project"));
    app.key(KeyCode::Enter);
    assert!(compact(&app).contains("Locate project"));
    app.inputs[0] = InputState::new(moved.display().to_string());
    let check = app.update(Msg::Accept).unwrap();
    run_job(&mut app, check).await;
    app.update(Msg::Accept);
    scan(&mut app).await;
    assert_eq!(app.projects.rows.len(), 1);
    assert_eq!(app.selected_project().unwrap().path, moved);
    assert!(app.projects.registry.excluded(&dir));
    Ok(())
}

#[tokio::test]
async fn refresh_preserves_identity_and_forget_wins_over_discovery() -> Result<()> {
    let (_tmp, mut paths) = fixture()?;
    let dir = project_at(&paths, "Zephyr", "4.5.1")?;
    paths.settings.discovery.godot = false;
    paths.settings.discovery.roots = vec![dir.parent().unwrap().into()];
    managed(&paths, "4.5.1-stable")?;
    let mut app = App::new(paths.clone());
    scan(&mut app).await;
    app.update(Msg::Tab(Page::Projects));
    project_at(&paths, "apple", "")?;
    app.projects.refresh(true);
    scan(&mut app).await;
    assert_eq!(app.row, 1);
    assert_eq!(app.selected_project().unwrap().path, dir);
    app.update(Msg::Tab(Page::Installed));
    let inspect = app.key(KeyCode::Char('d')).unwrap();
    run_job(&mut app, inspect).await;
    assert!(compact(&app).contains("Zephyr · Project pin"));
    assert!(!compact(&app).contains("apple"));
    let remove = app.update(Msg::Accept).unwrap();
    run_job(&mut app, remove).await;
    app.update(Msg::Tab(Page::Projects));
    assert_eq!(
        app.project_status(app.selected_project().unwrap()),
        "Missing editor"
    );
    app.projects.refresh(true);
    app.poll_projects().await;
    app.key(KeyCode::Char('d'));
    assert!(compact(&app).contains("Forget project"));
    app.update(Msg::Accept);
    scan(&mut app).await;
    assert!(app.projects.registry.excluded(&dir));
    let mut reopened = App::new(paths);
    scan(&mut reopened).await;
    assert_eq!(reopened.projects.rows.len(), 1);
    assert_eq!(
        std::fs::read_to_string(dir.join(".godot-version"))?,
        "4.5.1"
    );
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn open_with_and_changed_requirements_do_not_rewrite_preferences() -> Result<()> {
    use std::fs;
    let (_tmp, mut paths) = fixture()?;
    let dir = project_at(&paths, "Moon Bay", "4.5")?;
    let editor = managed(&paths, "4.5-stable")?;
    let other = managed(&paths, "4.6-stable")?;
    for b in [&editor, &other] {
        fs::write(&b.binary, format!("#!/bin/sh\necho {} $1 > opened", b.id))?
    }
    paths.settings.discovery.godot = false;
    paths.settings.discovery.remember = false;
    paths.cwd = dir.join("scenes");
    fs::create_dir(&paths.cwd)?;
    let mut app = App::new(paths.clone());
    app.update(Msg::Tab(Page::Projects));
    let p = app.selected_project().unwrap().clone();
    let job = app.key(KeyCode::Enter).unwrap();
    run_job(&mut app, job).await;
    app.editors.pop().unwrap().wait()?;
    assert_eq!(
        fs::read_to_string(dir.join("opened"))?.trim(),
        "4.5-stable --editor"
    );
    assert!(!paths.root.join("projects.toml").exists());
    app.key(KeyCode::Char('w'));
    app.update(Msg::Choice(1));
    app.update(Msg::Accept);
    assert!(compact(&app).contains("Compatibility warning"));
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    app.editors.pop().unwrap().wait()?;
    assert_eq!(
        fs::read_to_string(dir.join("opened"))?.trim(),
        "4.6-stable --editor"
    );
    assert_eq!(paths.local()?.as_deref(), Some("4.5"));
    assert!(paths.global()?.is_none());
    let stale = Job::OpenProject {
        project: Box::new(p),
        id: editor.id,
        mode: Mode::Editor,
    };
    paths.cwd = paths.root.clone();
    fs::write(dir.join(".godot-version"), "4.6")?;
    run_job(&mut app, stale.clone()).await;
    assert!(app.editors.is_empty() && app.activity[0].contains("requirement changed"));
    fs::remove_file(dir.join("project.godot"))?;
    run_job(&mut app, stale).await;
    assert!(app.editors.is_empty());
    Ok(())
}

fn click(app: &mut App, runtime: &mut Ratcn<App, Msg>, text: &str) -> Result<()> {
    use event::{MouseButton, MouseEvent, MouseEventKind};
    let lines = render_test(app, runtime, 100);
    let (row, line) = lines
        .iter()
        .enumerate()
        .find(|(_, l)| l.contains(text))
        .unwrap_or_else(|| panic!("{text} missing\n{}", lines.join("\n")));
    let col = line.split_once(text).unwrap().0.chars().count() as u16;
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        render_test(app, runtime, 100);
        let mouse = MouseEvent {
            kind,
            column: col + 2,
            row: row as u16,
            modifiers: event::KeyModifiers::NONE,
        };
        if let EventResult::Emit(msg) = runtime.handle_event(CtEvent::Mouse(mouse), app) {
            app.update(msg);
        }
    }
    Ok(())
}

#[tokio::test]
async fn integrated_layout_focus_mouse_and_cancel() -> Result<()> {
    let (_tmp, mut paths) = fixture()?;
    let game = project_at(&paths, "Avalon", "4.5")?;
    paths.settings.discovery.godot = false;
    paths
        .settings
        .discovery
        .roots
        .push(game.parent().unwrap().into());
    let id = "4.5-stable";
    let assets = [false, true].map(|tpl| {
        serde_json::json!({
            "name": github::filename(id, tpl).unwrap(),
            "size": 1048576,
            "browser_download_url": "http://127.0.0.1/unused"
        })
    });
    crate::core::paths::save(
        &paths.cache().join(format!("{id}.json")),
        serde_json::json!({"tag_name":id,"assets":assets}).to_string(),
    )?;
    let mut app = App::new(paths);
    app.releases.push(id.into());
    let mut runtime = test_runtime();
    for page in [
        Page::Available,
        Page::Projects,
        Page::Settings,
        Page::Installed,
    ] {
        app.key(KeyCode::Tab);
        assert_eq!(app.page, page)
    }
    app.key(KeyCode::BackTab);
    app.key(KeyCode::Left);
    assert_eq!(app.page, Page::Projects);
    scan(&mut app).await;
    for theme in ThemeChoice::ALL {
        app.form.theme = theme;
        let frame = compact(&app);
        for text in [
            "Selection",
            "Avalon",
            "Missing editor",
            "Project pin",
            "q Quit",
        ] {
            assert!(frame.contains(text), "{text}\n{frame}")
        }
    }
    let preview = app.key(KeyCode::Enter).unwrap();
    run_job(&mut app, preview).await;
    assert!(compact(&app).contains("Open Avalon when installation finishes"));
    click(&mut app, &mut runtime, "Export templates")?;
    assert!(app.install_templates);
    assert!(compact(&app).contains("2.0 MiB"));
    app.update(Msg::Accept);
    assert_eq!(app.downloads.queued(), 2);
    let job = app.key(KeyCode::Enter).unwrap();
    run_job(&mut app, job).await;
    app.update(Msg::Accept);
    assert_eq!(app.downloads.items.len(), 2);
    assert_eq!(app.downloads.consumers(1).len(), 1);
    assert!(compact(&app).contains("+2 queued"));
    click(&mut app, &mut runtime, "4.5-stable · Editor")?;
    click(&mut app, &mut runtime, "Templates    Queued")?;
    assert_eq!(app.downloads.selection(), 1);
    app.update(Msg::Choice(0));
    app.download_action('x');
    assert!(compact(&app).contains("Cancel launch · Avalon"));
    app.update(Msg::Close);
    app.update(Msg::Close);
    assert!(app.focus.contains_path(["builds"]));
    app.request_quit();
    assert!(compact(&app).contains("▶ [ Continue downloading ]"));
    app.update(Msg::Close);
    assert!(!app.quitting);
    app.key(KeyCode::Char('d'));
    app.update(Msg::Accept);
    assert!(app.downloads.consumers(1).is_empty());
    app.request_quit();
    app.update(Msg::Accept);
    assert!(!app.downloads.busy() && app.quitting);
    assert!(
        app.activity
            .iter()
            .any(|s| s.contains("Automatic launch cancelled"))
    );
    Ok(())
}

fn cached_fixture(paths: &Paths, id: &str, tpl: bool, valid: bool) -> Result<()> {
    use crate::core::verifier;
    use std::{fs, io::Write};
    use zip::{ZipWriter, write::SimpleFileOptions};
    fs::create_dir_all(paths.downloads())?;
    let name = github::filename(id, tpl)?;
    let file = paths.downloads().join(&name);
    let mut zip = ZipWriter::new(fs::File::create(&file)?);
    let mut add = |path: &str, body: &str| -> Result<()> {
        zip.start_file(path, SimpleFileOptions::default())?;
        zip.write_all(body.as_bytes())?;
        Ok(())
    };
    if !valid {
        add("invalid", "broken")?
    } else if tpl {
        add("templates/version.txt", &id.replace('-', "."))?;
        add("templates/linux_debug.x86_64", "debug")?;
        add("templates/linux_release.x86_64", "release")?;
    } else {
        add(
            if cfg!(target_os = "macos") {
                "Godot.app/Contents/MacOS/Godot"
            } else {
                name.trim_end_matches(".zip")
            },
            "editor",
        )?;
    }
    zip.finish()?;
    let assets = [false, true].map(|tpl| {
        serde_json::json!({
            "name": github::filename(id, tpl).unwrap(),
            "size": 999999,
            "browser_download_url": "http://127.0.0.1/unused"
        })
    });
    fs::write(
        paths.cache().join(format!("{id}.json")),
        serde_json::json!({"tag_name":id,"assets":assets}).to_string(),
    )?;
    let mut sums = String::new();
    for t in [false, true] {
        let n = github::filename(id, t)?;
        if let Ok(hash) = verifier::file(&paths.downloads().join(&n)) {
            sums.push_str(&format!("{hash}  {n}\n"))
        }
    }
    fs::write(paths.cache().join(format!("{id}-SHA512-SUMS.txt")), sums)?;
    Ok(())
}

async fn drain_queue(app: &mut App) {
    use downloads::State::Active;
    tokio::time::timeout(Duration::from_secs(10), async {
        while app.downloads.busy() {
            app.poll_downloads().await;
            assert!(
                app.downloads
                    .items
                    .iter()
                    .filter(|i| i.state == Active)
                    .count()
                    <= 1
            );
            tokio::time::sleep(Duration::from_millis(2)).await
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn queue_runs_past_failure_and_retries_only_the_missing_component() -> Result<()> {
    use downloads::State::*;
    use std::fs;
    let (_tmp, paths) = fixture()?;
    let mut app = App::new(paths.clone());
    let first = "4.5-stable";
    let second = "4.6-stable";
    cached_fixture(&paths, first, false, false)?;
    cached_fixture(&paths, first, true, false)?;
    cached_fixture(&paths, second, false, true)?;
    for id in [first, second] {
        let job = app.preview_download(id.into(), false).unwrap();
        run_job(&mut app, job).await;
        if id == first {
            app.update(Msg::Toggle('t'));
        }
        let frame = compact(&app);
        assert!(frame.contains("Verified cache") && frame.contains("0.0 MiB"));
        app.update(Msg::Accept);
    }
    drain_queue(&mut app).await;
    assert_eq!(
        app.downloads
            .items
            .iter()
            .map(|i| i.state)
            .collect::<Vec<_>>(),
        [Failed, Blocked, Installed]
    );
    assert!(app.usable(second) && !app.usable(first));
    cached_fixture(&paths, first, false, true)?;
    app.downloads.selected = Some(1);
    app.download_action('r');
    drain_queue(&mut app).await;
    assert!(app.usable(first));
    assert_eq!(app.downloads.items[1].state, Failed);
    fs::remove_file(paths.downloads().join(github::filename(first, false)?))?;
    cached_fixture(&paths, first, true, true)?;
    app.downloads.selected = Some(2);
    app.download_action('r');
    assert!(app.downloads.using(first));
    app.row = 0;
    for key in ['c', 'd', 'v'] {
        assert!(app.key(KeyCode::Char(key)).is_none());
        assert!(app.modal.is_none())
    }
    app.row = 1;
    assert!(matches!(app.key(KeyCode::Enter),Some(Job::Launch(id))if id==second));
    drain_queue(&mut app).await;
    assert_eq!(app.templates(first), TemplateStatus::Installed);
    assert!(app.downloads.items.iter().all(|i| i.state == Installed));
    assert!(!compact(&app).contains("+1 queued"));
    Ok(())
}

#[tokio::test]
async fn repeated_setup_across_publication_only_launches_once() -> Result<()> {
    let (_tmp, mut paths) = fixture()?;
    let id = "4.5-stable";
    paths.cwd = project_at(&paths, "Windward", "4.5")?;
    paths.settings.discovery.godot = false;
    cached_fixture(&paths, id, false, true)?;
    cached_fixture(&paths, id, true, true)?;
    let mut app = App::new(paths);
    app.update(Msg::Tab(Page::Projects));
    for attempt in 0..2 {
        let job = app.key(KeyCode::Enter).unwrap();
        run_job(&mut app, job).await;
        app.update(Msg::Toggle('t'));
        assert!(app.open_after && app.install_templates);
        if attempt == 1 {
            drain_queue(&mut app).await;
            assert_eq!(app.followups.len(), 1);
            assert_eq!(app.templates(id), TemplateStatus::Installed);
        }
        app.update(Msg::Accept);
    }
    assert_eq!(app.followups.len(), 1);
    assert_eq!(app.downloads.items.len(), 2);
    assert!(!app.downloads.busy());
    let job = app.key(KeyCode::Char('t')).unwrap();
    run_job(&mut app, job).await;
    app.update(Msg::Accept);
    assert_eq!(app.downloads.queued(), 1);
    assert!(app.downloads.current().unwrap().templates);
    Ok(())
}

#[tokio::test]
async fn empty_views_discovery_settings_and_project_search() -> Result<()> {
    let (_tmp, mut paths) = fixture()?;
    paths.settings.discovery.godot = false;
    let game = project_at(&paths, "Nightfall Ω", "studio-nightly")?;
    let mut app = App::new(paths);
    scan(&mut app).await;
    assert!(compact(&app).contains("No editors installed"));
    click(&mut app, &mut test_runtime(), "Browse Godot releases")?;
    assert_eq!(app.page, Page::Available);
    app.update(Msg::Tab(Page::Projects));
    assert!(compact(&app).contains("No projects registered"));
    app.key(KeyCode::Char('D'));
    assert!(compact(&app).contains("No downloads this session"));
    app.update(Msg::Close);
    app.update(Msg::Tab(Page::Settings));
    app.key(KeyCode::Char('j'));
    assert!(compact(&app).contains("No directories configured"));
    click(&mut app, &mut test_runtime(), "Scan configured directories")?;
    assert!(!app.form.discovery.startup);
    app.update(Msg::Close);
    app.key(KeyCode::Char('d'));
    assert!(app.form.discovery.startup);
    app.key(KeyCode::Char('j'));
    app.update(Msg::DialogAction('a'));
    app.inputs[0] = InputState::new(game.parent().unwrap().to_string_lossy());
    let check = app.update(Msg::Accept).unwrap();
    run_job(&mut app, check).await;
    assert_eq!(app.form.discovery.roots.len(), 1);
    app.update(Msg::Close);
    let save = app.key(KeyCode::Char('s')).unwrap();
    run_job(&mut app, save).await;
    scan(&mut app).await;
    app.update(Msg::Tab(Page::Projects));
    for query in ["NIGHTFALL", "games", "absent"] {
        app.key(KeyCode::Char('/'));
        app.inputs[0] = InputState::new(query);
        app.update(Msg::Accept);
        assert_eq!(app.ids().len(), usize::from(query != "absent"));
    }
    app.key(KeyCode::Esc);
    assert_eq!(app.selected_project().unwrap().path, game);
    app.key(KeyCode::Enter);
    assert!(app.modal == Some(Modal::Register));
    assert_eq!(app.inputs[0].value(), "studio-nightly");
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn run_game_uses_project_root_and_only_records_successful_starts() -> Result<()> {
    use std::fs;
    let (_tmp, mut paths) = fixture()?;
    paths.settings.discovery.godot = false;
    let a = project_at(&paths, "A", "")?;
    let b = project_at(&paths, "B", "")?;
    fs::copy(a.join("project.godot"), b.join("project.godot"))?;
    let pin = a.parent().unwrap().join(".godot-version");
    fs::write(&pin, "4.5")?;
    let build = managed(&paths, "4.5-stable")?;
    let other = managed(&paths, "4.6-stable")?;
    paths.select(&other.id, false)?;
    fs::write(
        &build.binary,
        "#!/bin/sh\ntest $# = 0 || exit 1\npwd > ran\n",
    )?;
    let mut registry = crate::core::projects::Registry::default();
    registry.register(&a);
    registry.register(&b);
    registry.save(&paths)?;
    let mut app = App::new(paths.clone());
    scan(&mut app).await;
    app.update(Msg::Tab(Page::Projects));
    assert!(compact(&app).contains("g Run"));
    assert_eq!(app.last_launch(app.selected_project().unwrap()), "Unknown");
    for success in [true, false] {
        if !success {
            fs::write(&build.binary, "#!/bin/sh\nexit 5\n")?;
            app.row = 1;
        }
        let job = app.key(KeyCode::Char('g')).unwrap();
        run_job(&mut app, job).await;
        for _ in 0..200 {
            app.poll_editors();
            if app.editors.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(app.editors.is_empty());
        assert_eq!(
            app.last_launch(app.selected_project().unwrap()) != "Unknown",
            success
        );
    }
    assert_eq!(
        fs::read_to_string(a.join("ran"))?.trim(),
        a.to_str().unwrap()
    );
    assert_eq!(fs::read_to_string(pin)?, "4.5");
    assert_eq!(paths.global()?, Some(other.id));
    let mut app = App::new(paths);
    scan(&mut app).await;
    assert!(app.last_launch(&app.projects.rows[0]).ends_with("UTC"));
    assert_eq!(app.last_launch(&app.projects.rows[1]), "Unknown");
    assert!(app.view.history.launches.contains_key(&build.id));
    assert_eq!(app.view.history.launches.len(), 1);
    Ok(())
}

#[test]
fn updates_are_numeric_scoped_and_available_from_legacy_cache() -> Result<()> {
    use crate::core::version::Upgrade::*;
    use serde_json::json;
    let (_tmp, paths) = fixture()?;
    let id = "4.4.2-stable-mono";
    managed(&paths, id)?;
    let beta = "4.5-beta2";
    managed(&paths, beta)?;
    let binary = paths.cwd.join("custom");
    make_editor(&binary)?;
    paths.register("4.3-stable", &binary, None)?;
    let release = |id: &str| {
        json!({
            "tag_name":id.trim_end_matches("-mono"),
            "assets":[{"name":github::filename(id,false).unwrap(), "browser_download_url":"https://example.invalid"}]
        })
    };
    let rows = [
        release("4.4.9-stable-mono"),
        release("4.4.10-stable-mono"),
        release("4.4.11-stable"),
        release("4.9-stable-mono"),
        release("4.10-stable-mono"),
        release("5.0-stable-mono"),
        json!({"tag_name":"6.0-stable","assets":[]}),
        release("4.5-beta9"),
        release("4.5-beta10"),
        release("4.5-rc1"),
    ];
    for file in ["releases.json", "pre-releases.json"] {
        crate::core::paths::save(&paths.cache().join(file), serde_json::to_vec(&rows)?)?;
    }
    let mut app = App::new(paths);
    assert_eq!(
        app.candidates(id),
        [
            (Patch, "4.4.10-stable-mono"),
            (Minor, "4.10-stable-mono"),
            (Major, "5.0-stable-mono")
        ]
    );
    assert_eq!(app.candidates(beta), [(Prerelease, "4.5-beta10")]);
    assert!(app.candidates("4.3-stable").is_empty());
    app.filter_mut().criteria.flags[2] = true;
    assert!(app.ids().contains(&id) && app.ids().contains(&beta));
    assert!(!app.ids().contains(&"4.3-stable"));
    app.clear_filters();
    app.restore_row(Some(id));
    app.updates
        .catalogs
        .get_mut(&Channel::Stable)
        .unwrap()
        .timestamp = SystemTime::UNIX_EPOCH;
    assert!(compact(&app).contains("stale"));
    assert!(matches!(
        app.key(KeyCode::Char('U')),
        Some(Job::Releases(Channel::Stable, false))
    ));
    app.update(Msg::DialogAction('n'));
    assert!(compact(&app).contains("No release notes"));
    assert!(
        matches!(app.update(Msg::DialogAction('b')), Some(Job::Browser(url)) if url == "https://github.com/godotengine/godot/releases/tag/4.4.10-stable")
    );
    Ok(())
}

#[tokio::test]
async fn update_keeps_pins_and_only_changes_default_after_success() -> Result<()> {
    use std::fs;
    let old = "4.5-stable";
    let new = "4.5.1-stable";
    for case in ["keep", "switch", "changed", "failed", "cancelled"] {
        let (_tmp, paths) = fixture()?;
        managed(&paths, old)?;
        paths.select(old, false)?;
        fs::write(paths.cwd.join(".godot-version"), "4.5")?;
        cached_fixture(&paths, new, false, true)?;
        cached_fixture(&paths, new, true, case != "failed")?;
        let row = fs::read_to_string(paths.cache().join(format!("{new}.json")))?;
        fs::write(paths.cache().join("releases.json"), format!("[{row}]"))?;
        let mut app = App::new(paths.clone());
        app.key(KeyCode::Char('U'));
        app.update(Msg::Accept);
        assert!(compact(&app).contains("Current pin"));
        let preview = app.update(Msg::Accept).unwrap();
        run_job(&mut app, preview).await;
        assert!(!app.updates.make_default);
        app.update(Msg::Toggle('t'));
        if case != "keep" {
            app.update(Msg::Toggle('G'));
        }
        app.update(Msg::Accept);
        assert_eq!(app.downloads.queued(), 2);
        assert!(app.default_job().is_none());
        if case == "cancelled" {
            let key = app.downloads.items[0].key;
            app.cancel_item(key);
        }
        if case == "changed" {
            paths.set_global(None)?;
        }
        drain_queue(&mut app).await;
        let change = app.default_job();
        assert_eq!(change.is_some(), matches!(case, "switch" | "changed"));
        if let Some(job) = change {
            run_job(&mut app, job).await;
        }
        let expected = match case {
            "changed" => None,
            "switch" => Some(new),
            _ => Some(old),
        };
        assert_eq!(paths.global()?.as_deref(), expected, "{case}");
        assert_eq!(paths.local()?.as_deref(), Some("4.5"));
        assert!(paths.load(old).is_ok());
        assert_eq!(paths.load(new).is_ok(), case != "cancelled");
    }
    Ok(())
}

async fn storage_fixture(paths: &Paths, id: &str) -> Result<()> {
    for templates in [false, true] {
        cached_fixture(paths, id, templates, true)?;
        let (tx, _rx) = mpsc::channel(32);
        crate::core::installer::install(
            paths.clone(),
            id.into(),
            templates,
            tx,
            Default::default(),
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn cleanup_components_and_retained_templates() -> Result<()> {
    use crate::core::storage::{Inventory, Kind, cleanup};
    let (_tmp, paths) = fixture()?;
    let id = "4.8-stable";
    storage_fixture(&paths, id).await?;
    paths.select(id, false)?;
    let mut app = App::new(paths.clone());
    let job = app.key(KeyCode::Char('d')).unwrap();
    run_job(&mut app, job).await;
    assert_eq!(app.components().count(), 3);
    assert_eq!(app.removal_parts().len(), 1);
    assert!(compact(&app).contains("Also delete"));
    app.update(Msg::DialogAction('z'));
    let bytes = app
        .removal_parts()
        .iter()
        .filter_map(|p| p.bytes)
        .sum::<u64>();
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    assert!(
        app.notice
            .as_ref()
            .unwrap()
            .message
            .contains(&bytes.to_string())
    );
    assert!(paths.folder(id).is_dir() && paths.global()?.is_none());
    assert_eq!(paths.archives()?.len(), 1);
    let inv = Inventory::scan(&paths)?;
    let part = inv
        .parts
        .iter()
        .find(|p| p.kind == Kind::Templates)
        .unwrap();
    assert!(part.orphan && !part.protected);
    let job = app.key(KeyCode::Char('S')).unwrap();
    run_job(&mut app, job).await;
    assert!(compact(&app).contains("orphan"));
    app.view.choice = inv
        .parts
        .iter()
        .position(|p| p.kind == Kind::Templates)
        .unwrap();
    app.update(Msg::Accept);
    assert!(app.modal == Some(Modal::Cleanup) && app.focus.contains_path(["dialog", "cancel"]));
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    assert!(!paths.folder(id).exists());
    let inv = Inventory::scan(&paths)?;
    assert_eq!(inv.parts.len(), 1);
    assert_eq!(cleanup(&paths, &inv.parts)?, inv.parts[0].bytes.unwrap());
    assert!(paths.archives()?.is_empty());
    Ok(())
}

#[tokio::test]
async fn cleanup_refuses_shared_unmanaged_and_changed_files() -> Result<()> {
    use crate::core::storage::{Inventory, Kind, cleanup};
    use std::fs;
    let (_tmp, paths) = fixture()?;
    let id = "4.7-stable";
    storage_fixture(&paths, id).await?;
    let build = paths.load(id)?;
    let tpl = build.templates.clone();
    let extra = paths.folder("4.6-stable");
    fs::create_dir_all(&extra)?;
    fs::write(extra.join("keep"), "keep")?;
    let fake = paths
        .downloads()
        .join(github::filename("4.6-stable", false)?);
    fs::write(&fake, "keep")?;
    let inv = Inventory::scan(&paths)?;
    for p in inv.parts.iter().filter(|p| p.id != id) {
        assert!(p.protected && cleanup(&paths, std::slice::from_ref(p)).is_err());
    }
    let part = inv.parts.into_iter().find(|p| p.path == tpl).unwrap();
    assert_eq!(part.kind, Kind::Templates);
    let exe = paths.cwd.join("other");
    make_editor(&exe)?;
    paths.register("shared", &exe, Some(&tpl))?;
    let shared = Inventory::scan(&paths)?;
    assert_eq!(shared.parts.iter().filter(|p| p.path == tpl).count(), 1);
    assert!(cleanup(&paths, std::slice::from_ref(&part)).is_err());
    paths.remove("shared")?;
    let file = tpl.join("linux_debug.x86_64");
    fs::write(&file, "other")?;
    assert!(cleanup(&paths, std::slice::from_ref(&part)).is_err());
    assert_eq!(fs::read_to_string(&file)?, "other");
    fs::write(&file, "debug")?;
    assert!(cleanup(&paths, &[part])? > 0);
    assert!(paths.load(id)?.template_receipt.is_none());
    assert!(build.binary.exists() && fake.exists() && extra.exists() && !tpl.exists());
    Ok(())
}

#[tokio::test]
async fn discard_only_verified_component_after_install() -> Result<()> {
    let (_tmp, mut paths) = fixture()?;
    let id = "4.8-stable";
    cached_fixture(&paths, id, false, true)?;
    cached_fixture(&paths, id, true, true)?;
    let mut app = App::new(paths.clone());
    app.update(Msg::Tab(Page::Settings));
    app.key(KeyCode::Char('x'));
    assert!(app.form.dirty(&paths));
    app.form.save(&mut paths)?;
    assert!(paths.settings.discard_archives);
    app.paths = paths.clone();
    app.update(Msg::Tab(Page::Available));
    app.releases = vec![id.to_owned()];
    let job = app.key(KeyCode::Enter).unwrap();
    run_job(&mut app, job).await;
    app.update(Msg::Accept);
    drain_queue(&mut app).await;
    assert!(paths.load(id)?.binary.exists());
    assert_eq!(
        paths.archives()?,
        [paths.downloads().join(github::filename(id, true)?)]
    );
    Ok(())
}

#[tokio::test]
async fn build_criteria_combine_and_preserve_selection() -> Result<()> {
    use library::Sort;
    let (_tmp, paths) = fixture()?;
    let a = "4.9-stable";
    let b = "4.10-stable";
    managed(&paths, a)?;
    storage_fixture(&paths, b).await?;
    let exe = paths.cwd.join("local");
    make_editor(&exe)?;
    paths.register("mine", &exe, None)?;
    let mut app = App::new(paths.clone());
    scan(&mut app).await;
    assert_eq!(app.selected(), Some(a));
    app.key(KeyCode::Char('*'));
    app.key(KeyCode::Char('F'));
    app.update(Msg::Choice(7));
    app.update(Msg::DialogAction(' '));
    app.update(Msg::Accept);
    assert_eq!(app.ids(), [b, a, "mine"]);
    assert_eq!(app.selected(), Some(a));
    app.filter_mut().criteria.flags[1] = true;
    app.filter_mut().criteria.flags[4] = true;
    assert_eq!(app.ids(), [a]);
    app.update(Msg::Tab(Page::Available));
    assert!(app.filter().criteria == Default::default());
    app.releases = vec![a.into(), b.into(), "4.11-stable".into()];
    app.filter_mut().criteria.flags[0] = true;
    assert_eq!(app.ids(), [a, b]);
    app.update(Msg::Tab(Page::Installed));
    assert_eq!(app.ids(), [a]);
    app.key(KeyCode::Esc);
    app.filter_mut().criteria.flags[3] = true;
    assert_eq!(app.ids(), ["mine"]);
    app.key(KeyCode::Esc);
    app.filter_mut().criteria.flags[5] = true;
    app.local = Some(a.into());
    assert_eq!(app.ids(), [b, "mine"]);
    app.projects.incomplete = true;
    assert!(app.ids().is_empty());
    app.key(KeyCode::Esc);
    app.filter_mut().criteria.sort = Sort::Installed;
    assert_eq!(app.ids().last(), Some(&a));
    app.change_history(b.into(), Some(123));
    app.filter_mut().criteria.sort = Sort::Launch;
    assert_eq!(app.ids()[0], b);
    app.filter_mut().criteria.sort = Sort::Size;
    app.set_inventory(crate::core::storage::Inventory::scan(&paths)?);
    assert_eq!(app.ids()[0], b);
    let app = App::new(paths);
    assert!(app.view.history.favorites.contains(a));
    assert_eq!(app.view.history.launches.get(b), Some(&123));
    Ok(())
}

#[test]
fn palette_keyboard_focus_and_confirmation() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    managed(&paths, "4.8-stable")?;
    let mut app = App::new(paths);
    let mut runtime = test_runtime();
    let mut press = |app: &mut App, code| {
        render_test(app, &mut runtime, 80);
        if let EventResult::Emit(msg) =
            runtime.handle_event(CtEvent::Key(event::KeyEvent::from(code)), app)
        {
            return app.update(msg);
        }
        None
    };
    for page in [
        Page::Installed,
        Page::Available,
        Page::Projects,
        Page::Settings,
    ] {
        app.update(Msg::Tab(page));
        let field = if page == Page::Settings {
            settings::FIELDS[1]
        } else {
            "builds"
        };
        app.focus = FocusState::intent([field]);
        app.open(Modal::Palette);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.view.choice, 1);
        press(&mut app, KeyCode::Up);
        assert_eq!(app.view.choice, 0);
        for c in "cache".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(app.commands().len(), 1);
        press(&mut app, KeyCode::Esc);
        assert!(app.modal.is_none() && app.focus.contains_path([field]));
    }
    app.update(Msg::Tab(Page::Installed));
    app.open(Modal::Palette);
    app.progress = Some(Progress::Stage("busy"));
    for c in "delete managed".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert!(compact(&app).contains("Wait for the current operation"));
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert!(app.modal == Some(Modal::Palette));
    app.progress = None;
    assert!(matches!(
        press(&mut app, KeyCode::Enter),
        Some(Job::InspectRemoval { .. })
    ));
    assert!(app.modal == Some(Modal::Delete) && app.focus.contains_path(["dialog", "cancel"]));
    Ok(())
}

#[tokio::test]
async fn cache_preview_is_bound_to_verified_paths() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let id = "4.8-stable";
    storage_fixture(&paths, id).await?;
    let mut app = App::new(paths.clone());
    let job = app.key(KeyCode::Char('c')).unwrap();
    run_job(&mut app, job).await;
    assert!(compact(&app).contains("export_templates.tpz"));
    let job = app.update(Msg::Accept).unwrap();
    cached_fixture(&paths, "4.9-stable", false, true)?;
    run_job(&mut app, job).await;
    assert_eq!(
        paths.archives()?,
        [paths
            .downloads()
            .join(github::filename("4.9-stable", false)?)]
    );
    assert!(paths.load(id)?.binary.exists() && paths.folder(id).exists());
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn replaced_template_links_and_modified_editors_are_protected() -> Result<()> {
    use crate::core::storage::{Inventory, Kind, cleanup};
    use std::{fs, os::unix::fs::symlink};
    let (_tmp, paths) = fixture()?;
    let id = "4.8-stable";
    storage_fixture(&paths, id).await?;
    let parts = Inventory::scan(&paths)?.parts;
    let tpl = parts.iter().find(|p| p.kind == Kind::Templates).unwrap();
    let backup = paths.cwd.join("backup");
    fs::rename(&tpl.path, &backup)?;
    symlink(&backup, &tpl.path)?;
    assert!(cleanup(&paths, std::slice::from_ref(tpl)).is_err());
    assert!(backup.join("version.txt").is_file());
    fs::remove_file(&tpl.path)?;
    fs::rename(&backup, &tpl.path)?;
    let binary = paths.load(id)?.binary;
    fs::write(&binary, "edited")?;
    assert!(cleanup(&paths, &parts).is_err());
    assert!(tpl.path.exists() && binary.exists() && paths.archives()?.len() == 2);
    Ok(())
}

#[tokio::test]
async fn switch_project_directory_and_restore_without_changing_pins() -> Result<()> {
    use crate::core::desktop::Desktop;
    use std::fs;
    let (_tmp, paths) = fixture()?;
    let original = std::env::current_dir()?;
    let a = project_at(&paths, "Glacier Ω", "4.4")?;
    let b = project_at(&paths, "Second", "")?;
    let parent = b.parent().unwrap().join(".godot-version");
    fs::write(&parent, "4.5")?;
    for id in ["4.4-stable", "4.5-stable"] {
        managed(&paths, id)?;
    }
    paths.set_global(Some("4.4-stable".into()))?;
    let mut app = App::new(paths.clone());
    app.projects.rows = [&a, &b].map(|p| Project::inspect(&paths, p)).to_vec();
    app.filter_mut().query = "absent".into();
    for (i, dir, expected) in [(0, &a, "4.4-stable"), (1, &b, "4.5-stable")] {
        app.update(Msg::Tab(Page::Projects));
        app.row = i;
        app.desktop = None;
        assert!(app.key(KeyCode::Char('O')).is_none());
        app.key(KeyCode::Char(' '));
        assert!(compact(&app).contains("Set working directory"));
        app.update(Msg::Menu(false));
        if i == 1 {
            app.desktop = Some(Desktop::Finder);
            app.key(KeyCode::Char(' '));
            assert!(compact(&app).contains("Finder"));
            app.update(Msg::Menu(false));
            assert!(matches!(app.update(Msg::Action('O')),Some(Job::Folder(_,path)) if path==b));
            assert_eq!(app.paths.cwd, a);
        }
        let job = app.update(Msg::Action('o')).unwrap();
        run_job(&mut app, job).await;
        assert_eq!(&app.paths.cwd, dir);
        assert_eq!(app.projects.current.as_ref(), Some(dir));
        assert!(app.page == Page::Installed);
        assert_eq!(app.selected(), Some(expected));
        assert!(compact(&app).contains(dir.file_name().unwrap().to_str().unwrap()));
        assert_eq!(app.can_unpin(), i == 0);
        assert!(app.editors.is_empty());
    }
    assert!(!b.join(".godot-version").exists());
    app.row = app.ids().iter().position(|id| *id == "4.4-stable").unwrap();
    app.key(KeyCode::Char('l'));
    let job = app.update(Msg::Accept).unwrap();
    run_job(&mut app, job).await;
    assert_eq!(
        fs::read_to_string(b.join(".godot-version"))?.trim(),
        "4.4-stable"
    );
    assert_eq!(fs::read_to_string(&parent)?, "4.5");
    assert_eq!(fs::read_to_string(a.join(".godot-version"))?, "4.4");
    app.update(Msg::Tab(Page::Projects));
    app.row = 0;
    fs::rename(&a, a.with_file_name("moved"))?;
    let job = app.key(KeyCode::Char('o')).unwrap();
    run_job(&mut app, job).await;
    assert!(app.notice.as_ref().unwrap().error);
    assert_eq!(app.paths.cwd, b);
    let job = app.key(KeyCode::Char('H')).unwrap();
    run_job(&mut app, job).await;
    assert_eq!(app.paths.cwd, paths.cwd);
    assert!(app.local.is_none() && app.projects.current.is_none());
    assert_eq!(app.selected(), Some("4.4-stable"));
    assert_eq!(std::env::current_dir()?, original);
    Ok(())
}

#[test]
fn download_limit_settings() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let mut app = App::new(paths);
    app.update(Msg::Tab(Page::Settings));
    app.update(Msg::Category(3));
    assert!(compact(&app).contains("Blank or 0 for unlimited"));
    for invalid in ["-1", "1.2", "4294967296", "abc"] {
        app.update(Msg::Setting(4, InputState::new(invalid)));
        assert!(app.save_settings().is_none());
        assert!(app.focus.contains_path([settings::FIELDS[4]]));
        assert!(compact(&app).contains("Enter a whole number"));
        assert_eq!(app.paths.settings.download_limit_kib, 0);
    }
    for (value, expected) in [("512", 512), ("0", 0), ("1024", 1024), ("", 0)] {
        app.update(Msg::Setting(4, InputState::new(value)));
        assert!(matches!(app.save_settings(), Some(Job::Refresh)));
        assert!(!app.form.dirty(&app.paths));
        let saved: crate::core::paths::Settings = toml::from_str(&std::fs::read_to_string(
            app.paths.root.join("config.toml"),
        )?)?;
        assert_eq!(saved.download_limit_kib, expected);
    }
    Ok(())
}

#[tokio::test]
async fn development_channel_persists_and_installs_without_templates() -> Result<()> {
    use std::fs;
    let (_tmp, paths) = fixture()?;
    let mut app = App::new(paths);
    assert_eq!(app.channel, Channel::Stable);
    app.update(Msg::Tab(Page::Settings));
    for _ in 0..3 {
        app.key(KeyCode::Char('p'));
    }
    app.update(Msg::Category(3));
    assert!(
        compact(&app)
            .lines()
            .any(|l| l.contains("Default channel") && l.contains("DEV"))
    );
    app.save_settings();
    let mut paths = app.paths.clone();
    paths.settings = toml::from_str(&fs::read_to_string(paths.root.join("config.toml"))?)?;
    let id = "4.7-dev10";
    cached_fixture(&paths, id, false, true)?;
    let file = paths.cache().join(format!("{id}.json"));
    let mut release: github::Release = serde_json::from_slice(&fs::read(&file)?)?;
    release.assets.truncate(1);
    fs::write(file, serde_json::to_vec(&release)?)?;
    let mut app = App::new(paths);
    assert_eq!(app.channel, Channel::Dev);
    app.update(Msg::Tab(Page::Available));
    app.releases = vec![id.to_owned()];
    let job = app.key(KeyCode::Enter).unwrap();
    run_job(&mut app, job).await;
    let screen = compact(&app);
    assert!(
        screen.contains("Development build") && screen.contains("Export templates unavailable"),
        "{screen}"
    );
    app.update(Msg::Toggle('t'));
    assert!(!app.install_templates);
    app.update(Msg::Accept);
    drain_queue(&mut app).await;
    assert!(app.usable(id));
    assert_eq!(app.update_channel(id), Some(Channel::Dev));
    assert_eq!(app.templates(id), TemplateStatus::Missing);
    Ok(())
}

#[test]
fn compact_settings_and_release_controls() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let mut app = App::new(paths);
    app.update(Msg::Tab(Page::Available));
    let releases = compact(&app);
    for label in ["/ Search", "p Stable", "m All", "F Filters"] {
        assert!(releases.contains(label), "{releases}");
    }
    app.update(Msg::Tab(Page::Settings));
    let mut runtime = test_runtime();
    for (index, layout) in ["Split", "Stacked"].into_iter().enumerate() {
        app.update(Msg::Layout(index));
        let lines = render_test(&app, &mut runtime, 56);
        let screen = lines.join("\n");
        for label in [layout, "Terminal", "Café Racer", "Enter Open", "Ctrl+P"] {
            assert!(screen.replace("  ", " ").contains(label), "{screen}");
        }
        assert!(
            lines
                .iter()
                .any(|row| row.contains("Café Racer ") && row.contains("Ready")),
            "{screen}"
        );
    }
    Ok(())
}

#[test]
fn appearance_migrates_previews_and_persists_independently() -> Result<()> {
    let (_tmp, mut paths) = fixture()?;
    assert_eq!(paths.settings.layout, LayoutChoice::Split);
    assert_eq!(paths.settings.theme, ThemeChoice::Terminal);
    paths.settings = toml::from_str("theme = 'dracula'")?;
    let mut app = App::new(paths);
    app.update(Msg::Tab(Page::Settings));
    assert!(!app.stacked());
    assert_eq!(app.theme(), ThemeChoice::Dracula);
    let mut runtime = test_runtime();
    click(&mut app, &mut runtime, "Split")?;
    assert_eq!(app.form.picker, Some("layout"));
    click(&mut app, &mut runtime, "Stacked")?;
    assert!(app.stacked());
    assert_eq!(app.theme(), ThemeChoice::Dracula);
    let preview = compact(&app);
    assert!(
        preview.contains("Café Racer")
            && preview.contains("Ready")
            && preview.contains("Open editor")
    );
    assert!(
        preview
            .lines()
            .any(|s| s.contains("Open editor") && s.contains("Space Actions"))
    );
    app.update(Msg::Theme(2));
    app.update(Msg::Category(3));
    app.update(Msg::Tab(Page::Installed));
    assert!(app.stacked() && app.theme() == ThemeChoice::Light);
    app.update(Msg::Tab(Page::Settings));
    app.key(KeyCode::Char('d'));
    assert!(!app.stacked() && app.theme() == ThemeChoice::Dracula);
    app.update(Msg::Layout(1));
    app.update(Msg::Theme(1));
    assert!(matches!(app.key(KeyCode::Char('s')), Some(Job::Refresh)));
    let mut paths = app.paths.clone();
    paths.settings = toml::from_str(&std::fs::read_to_string(paths.root.join("config.toml"))?)?;
    let restarted = App::new(paths);
    assert!(restarted.stacked() && restarted.theme() == ThemeChoice::Nord);
    Ok(())
}

#[test]
fn commands_and_mouse_confirm_global_and_restore_the_selected_build() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    managed(&paths, "4.4-stable")?;
    managed(&paths, "4.5-stable")?;
    paths.set_global(Some("4.5-stable".into()))?;
    let mut app = App::new(paths);
    app.restore_row(Some("4.4-stable"));
    let mut runtime = test_runtime();
    for layout in 0..2 {
        app.update(Msg::Layout(layout));
        app.key(KeyCode::Char(' '));
        assert!(app.menu);
        render_test(&app, &mut runtime, 100);
        if let EventResult::Emit(msg) =
            runtime.handle_event(CtEvent::Key(event::KeyEvent::from(KeyCode::Esc)), &app)
        {
            app.update(msg);
        }
        assert!(!app.menu && app.focus.contains_path(["builds"]));
        for method in 0..3 {
            match method {
                0 => assert!(app.key(KeyCode::Char('g')).is_none()),
                1 => {
                    click(&mut app, &mut runtime, "Space Actions")?;
                    click(&mut app, &mut runtime, "Set global default")?;
                }
                _ => {
                    app.open(Modal::Palette);
                    app.update(Msg::Edit(0, InputState::new("global default")));
                    click(&mut app, &mut runtime, "Set global default")?;
                }
            }
            assert!(
                app.modal == Some(Modal::Global) && app.focus.contains_path(["dialog", "cancel"])
            );
            let dialog = compact(&app);
            assert!(
                dialog.contains("Current     4.5-stable")
                    && dialog.contains("Proposed    4.4-stable")
            );
            app.update(Msg::Close);
            assert!(app.focus.contains_path(["builds"]));
            assert_eq!(app.selected(), Some("4.4-stable"));
            assert_eq!(app.paths.global()?.as_deref(), Some("4.5-stable"));
        }
    }
    app.key(KeyCode::Char('g'));
    assert!(
        matches!(app.update(Msg::Accept),Some(Job::Select{id,local:false}) if id=="4.4-stable")
    );
    Ok(())
}

#[test]
fn project_geometry_survives_resize_with_wide_names_and_all_themes() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    managed(&paths, "4.5-stable-mono")?;
    let mut app = App::new(paths);
    for name in [
        "Avalon",
        "Café Racer",
        "Tidal Gardens",
        "木漏れ日 — very long project name with spaces",
    ] {
        let dir = project_at(
            &app.paths,
            name,
            if name == "Avalon" {
                "4.5.1"
            } else {
                "4.5-mono"
            },
        )?;
        app.projects.rows.push(Project::inspect(&app.paths, &dir));
    }
    app.update(Msg::Tab(Page::Projects));
    app.row = 1;
    let id = app.selected().unwrap().to_owned();
    let mut runtime = test_runtime();
    for layout in 0..2 {
        app.update(Msg::Layout(layout));
        for theme in ThemeChoice::ALL {
            app.form.theme = theme;
            for (w, h) in [
                (80, 24),
                (120, 28),
                (160, 48),
                (67, 17),
                (220, 38),
                (80, 24),
            ] {
                let mut term = Terminal::new(TestBackend::new(w, h))?;
                term.draw(|f| ui::render(f, &app, &mut runtime, &mut Default::default()))?;
                let buf = term.backend().buffer();
                let lines: Vec<String> = buf
                    .content
                    .chunks(w as usize)
                    .map(|r| r.iter().map(|c| c.symbol()).collect())
                    .collect();
                assert!(lines[0].contains("cwd"));
                assert!(lines[h as usize - 1].contains("Ctrl+P"));
                assert_eq!(app.selected(), Some(id.as_str()));
                let y = lines
                    .iter()
                    .position(|l| l.contains("▸") && l.contains("Café Racer"))
                    .unwrap_or_else(|| panic!("{w}×{h}\n{}", lines.join("\n")));
                assert!(lines[y].contains(".NET"));
                assert_eq!(lines.iter().any(|l| l.contains("Selection")), layout == 0);
                if w >= 80 {
                    assert!(lines.iter().any(|l| l.contains("Tidal Gardens")));
                    assert!(lines.iter().any(|l| l.contains("Enter  Open editor")));
                    assert_eq!(lines.iter().filter(|l| l.contains("Ctrl+P")).count(), 1);
                    assert_eq!(
                        lines.iter().position(|l| l.contains("Enter  Open editor")),
                        Some(if layout == 0 {
                            17
                        } else {
                            (h - 4).min(29) as usize
                        })
                    );
                    let start = if layout == 1 {
                        (w.saturating_sub(144) / 2).max(2) + 1
                    } else {
                        3
                    };
                    let end = if layout == 1 {
                        w - start - 1
                    } else if w == 80 {
                        44
                    } else {
                        w / 2
                    };
                    assert_eq!(buf[(start, y as u16)].bg, buf[(end, y as u16)].bg);
                    assert_ne!(buf[(start, y as u16)].bg, buf[(3, 3)].bg);
                }
            }
        }
    }
    Ok(())
}
