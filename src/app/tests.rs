use super::*;
use ratatui::backend::TestBackend;
#[test]
fn navigate_and_filter() -> Result<()> {
    let tmp = tempfile::tempdir_in("target")?;
    let mut app = App::new(Paths {
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("templates"),
        cwd: tmp.path().to_owned(),
    });
    app.releases = vec!["4.4-stable".into(), "4.5-stable".into()];
    app.update(Msg::Tab(true));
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
    assert!(crate::core::verifier::verify(&app.paths, &app.builds[0]).is_err());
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
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("tpl"),
        cwd: tmp.path().to_owned(),
    });
    assert!(matches!(app.key(KeyCode::Tab), Some(Job::Releases)));
    app.finish(
        Job::Releases,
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
