use super::*;
use crate::core::github;
use ratatui::backend::TestBackend;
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
    fs::write(&binary, "editor")?;
    fs::create_dir(&templates)?;
    let mut app = App::new(Paths {
        settings: Default::default(),
        root: dir.join("gdvm"),
        templates: dir.join("tpl"),
        cwd: dir.clone(),
    });
    async fn execute(app: &mut App, job: Job) {
        let (tx, _rx) = mpsc::channel(32);
        app.begin(&job);
        let outcome = job.clone().run(app.paths.clone(), tx).await;
        app.finish(job, outcome);
    }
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
    execute(&mut app, job).await;
    assert_eq!(app.selected(), Some("nightly"));
    for key in ['u', 'l', 'v'] {
        let job = app.key(KeyCode::Char(key)).unwrap();
        execute(&mut app, job).await;
    }
    assert_eq!(app.paths.global()?.as_deref(), Some("nightly"));
    assert_eq!(app.paths.local()?.as_deref(), Some("nightly"));
    assert_eq!(app.checks["nightly"], "Verified");
    fs::write(templates.join("new"), "changed")?;
    let job = app.key(KeyCode::Char('v')).unwrap();
    execute(&mut app, job).await;
    assert_eq!(app.checks["nightly"], "Failed");
    assert!(app.activity[0].contains("mismatch"));
    assert!(!app.toasts.is_empty());
    fs::remove_file(templates.join("new"))?;
    fs::write(&binary, "changed")?;
    assert!(crate::core::verifier::verify(&app.paths, &app.builds[0], |_, _, _| {}).is_err());
    app.key(KeyCode::Char('d'));
    app.update(Msg::Close);
    assert!(app.paths.load("nightly").is_ok());
    app.key(KeyCode::Char('d'));
    let job = app.update(Msg::Accept).unwrap();
    execute(&mut app, job).await;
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
        Some(Job::Releases(Channel::Stable))
    ));
    app.finish(
        Job::Releases(Channel::Stable),
        Ok(Outcome::Releases(vec![
            "4.4-stable".into(),
            "4.4-stable-mono".into(),
            "4.5-stable-mono".into(),
        ])),
    );
    app.key(KeyCode::Char('m'));
    assert_eq!(app.ids(), ["4.4-stable"]);
    app.key(KeyCode::Char('m'));
    assert_eq!(app.ids().len(), 2);
    app.key(KeyCode::Char('/'));
    app.update(Msg::Edit(0, InputState::new("4.5")));
    app.update(Msg::Accept);
    assert_eq!(app.ids(), ["4.5-stable-mono"]);
    assert!(matches!(app.key(KeyCode::Char('i')),Some(Job::Engine(id)) if id=="4.5-stable-mono"));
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
        for text in ["Settings", "Available Releases", "q Quit"] {
            assert!(screen.contains(text), "{text} missing on {page:?}");
        }
        assert_eq!(screen.contains("Cache:"), page == Page::Settings);
        if page == Page::Settings {
            assert!(screen.contains("[t] Theme: Nord"));
            assert!(screen.contains("[p] Default channel: RC"));
        }
        if page == Page::Available {
            for text in ["[Enter/i]", "Channel: RC", "4.5-rc3", "All editions"] {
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
        (KeyCode::Char('p'), "4.4-stable"),
    ] {
        let job = app.key(key).unwrap();
        app.begin(&job);
        let result = job.clone().run(paths.clone(), tx.clone()).await;
        app.finish(job, result);
        assert_eq!(app.ids(), [expected]);
        assert!(app.toasts.is_empty());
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
    std::fs::write(&binary, "editor")?;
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
    assert!(matches!(app.key(KeyCode::Enter), Some(Job::Engine(id)) if id == "new"));
    app.update(Msg::Move(1, 0));
    assert!(matches!(app.key(KeyCode::Enter), Some(Job::Launch(id)) if id == "pinned"));
    app.update(Msg::Tab(Page::Installed));
    assert_eq!(app.selected(), Some("pinned"));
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
        modal_navigation(&mut key);
        if let EventResult::Emit(msg) = runtime.handle_event(CtEvent::Key(key), app) {
            return app.update(msg);
        }
        None
    };
    app.open(Modal::Register);
    press(&mut app, KeyCode::Char('y'));
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Char('n'));
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('t'));
    assert_eq!(app.inputs.each_ref().map(|v| v.value()), ["y", "n", "t"]);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Char('2'));
    assert_eq!(app.inputs[0].value(), "y2");
    press(&mut app, KeyCode::Esc);
    for modal in [Modal::Clear, Modal::Conflict, Modal::Delete] {
        app.open(modal);
        press(&mut app, KeyCode::Char('n'));
        assert!(app.modal.is_none());
        app.open(modal);
        press(&mut app, KeyCode::Right);
        assert!(press(&mut app, KeyCode::Enter).is_none());
        assert!(app.modal.is_none());
    }
    for confirm in [KeyCode::Char('y'), KeyCode::Enter] {
        app.open(Modal::Clear);
        assert!(matches!(press(&mut app, confirm), Some(Job::Clear)));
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
        assert_eq!(b[(0, 0)].symbol(), "g");
        assert_eq!(
            b[(0, 2)].bg == ratatui::style::Color::Reset,
            choice == ThemeChoice::Terminal
        );
        assert_eq!(
            b.content.iter().any(|cell| cell.symbol() == "╭"),
            choice == ThemeChoice::Nord
        );
        app.update(Msg::Tab(Page::Installed));
        assert_eq!(app.form.theme, ThemeChoice::Terminal);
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
        assert!(lines[2].starts_with("┌ Releases "));
        assert!(lines[2].contains("┐ ┌ Build inspector "));
        assert!(lines[3].contains("/ Search"));
        let top = lines
            .iter()
            .position(|s| s.contains("▶ 4.0-stable"))
            .unwrap();
        assert!(
            lines[top].contains("▶")
                && lines[top].contains(".NET")
                && lines[top].contains("Available")
        );
        assert!(lines[top + 1].contains("4.1-stable"));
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
    assert!(screen.iter().any(|s| s.contains("▶ 4.24-stable")));
    assert!(screen.iter().any(|s| s.contains("Build inspector")));
    assert!(
        screen[17..22]
            .iter()
            .any(|s| s.contains("Test notification") && s.contains("│"))
    );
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
    let row = lines.iter().position(|s| s.contains("4.4-stable")).unwrap() as u16;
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
        .position(|s| s.contains("▶ 4.0-stable"))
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
