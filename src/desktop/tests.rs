use super::*;
use std::fs;
use std::time::Instant;

fn frame(ctx: &Context, app: &mut Desktop, events: Vec<Event>, drops: Vec<DroppedFile>) {
    let input = RawInput {
        screen_rect: Some(box_at(0., 0., 1090., 724.)),
        events,
        dropped_files: drops,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.draw(ctx));
}
fn click(ctx: &Context, app: &mut Desktop, p: Pos2) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(p),
                Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::default(),
                },
            ],
            vec![],
        )
    }
}
fn complete(ctx: &Context, app: &mut Desktop) {
    let start = Instant::now();
    while app.busy() {
        assert!(start.elapsed() < Duration::from_secs(10));
        app.poll(ctx);
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!(!app.error, "{:?}", app.results)
}
#[test]
fn drop_queue_click_and_convert() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("source.png");
    image::RgbImage::new(24, 18).save(&src).unwrap();
    let ctx = Context::default();
    configure(&ctx);
    let mut app = Desktop::new(vec![], Engines::default());
    app.home = false;
    frame(&ctx, &mut app, vec![], vec![]);
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(pos2(310., 383.))],
        vec![DroppedFile {
            path: Some(src.clone()),
            ..Default::default()
        }],
    );
    assert_eq!(app.queue, vec![dunce::canonicalize(&src).unwrap()]);
    assert!(!app.busy());
    assert_eq!(app.settings.target, "jpg");
    assert_eq!(app.page, 0);
    frame(&ctx, &mut app, vec![], vec![]);
    click(&ctx, &mut app, pos2(475., 260.));
    assert_eq!(app.settings.target, "webp");
    click(&ctx, &mut app, pos2(840., 650.));
    complete(&ctx, &mut app);
    assert!(src.with_extension("webp").exists());
    assert_eq!(app.history.len(), 1);
    click(&ctx, &mut app, pos2(900., 130.));
    assert!(app.queue.is_empty());
    click(&ctx, &mut app, pos2(1044., 34.));
    assert!(app.dark);
}
#[test]
fn direct_drop_uses_incoming_formats() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("data.csv");
    fs::write(&src, "id,name\n1,Ada\n").unwrap();
    let ctx = Context::default();
    configure(&ctx);
    let mut app = Desktop::new(vec![], Engines::default());
    app.home = false;
    frame(&ctx, &mut app, vec![], vec![]);
    let choices = app.choices(std::slice::from_ref(&src));
    let target = choices[0];
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(pos2(310., 178.))],
        vec![DroppedFile {
            path: Some(src.clone()),
            ..Default::default()
        }],
    );
    complete(&ctx, &mut app);
    assert!(src.with_extension(target).exists());
}
#[test]
fn sectors_and_pages_cover_every_target() {
    let origin = pos2(200., 200.);
    for n in 1..catalog::TARGETS.len() {
        let formats = &catalog::TARGETS[..n];
        let mut all = vec![];
        for p in 0..n.div_ceil(8) {
            let visible = side(formats, p);
            for (k, fmt) in visible.iter().enumerate() {
                let angle = k as f32 * std::f32::consts::TAU / visible.len() as f32
                    - std::f32::consts::FRAC_PI_2;
                assert_eq!(
                    hit(origin, 180., origin + Vec2::angled(angle) * 150., visible),
                    Some(*fmt)
                );
                all.push(*fmt);
            }
            assert_eq!(hit(origin, 180., origin, visible), None);
        }
        assert_eq!(all, formats)
    }
}

#[test]
fn home_pick_repeat_and_cancel() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("drop.png");
    image::RgbImage::new(12, 9).save(&src).unwrap();
    let ctx = Context::default();
    configure(&ctx);
    let mut app = Desktop::new(vec![], Engines::default());
    assert!(app.home);
    let drop_file = |app: &mut Desktop| {
        frame(
            &ctx,
            app,
            vec![Event::PointerMoved(pos2(620., 330.))],
            vec![DroppedFile {
                path: Some(src.clone()),
                ..Default::default()
            }],
        );
        assert!(app.picker.is_some());
        frame(&ctx, app, vec![], vec![]);
    };
    for i in 1..=2 {
        drop_file(&mut app);
        click(&ctx, &mut app, pos2(620., 188.));
        complete(&ctx, &mut app);
        assert!(app.home && app.queue.is_empty() && app.picker.is_none());
        assert_eq!(app.history.len(), i);
    }
    assert!(src.with_extension("jpg").exists());
    assert!(tmp.path().join("drop (2).jpg").exists());
    drop_file(&mut app);
    click(&ctx, &mut app, pos2(32., 48.));
    assert!(app.queue.is_empty() && app.home && !app.busy());
    app.prefs.collect = true;
    app.home_add(vec![src], pos2(300., 300.));
    assert!(!app.home && app.picker.is_none());
}
#[test]
fn trigger_requires_motion_debounces_tab_and_resets() {
    let mut trigger = quick::Trigger::default();
    let now = Instant::now();
    let at = pos2(-440., 210.);
    trigger.sample(at, true, false, false, now);
    trigger.sample(at + vec2(1., 1.), true, false, false, now);
    assert!(trigger.center.is_none());
    let moved = at + vec2(40., 20.);
    assert!(trigger.sample(moved, true, true, false, now));
    assert_eq!(trigger.center, Some(moved));
    assert!(!trigger.sample(at, true, true, false, now));
    trigger.turn(19, -1);
    assert_eq!(trigger.page, 2);
    trigger.turn(19, 1);
    assert_eq!(trigger.page, 0);
    trigger.sample(at, false, false, false, now);
    assert!(trigger.center.is_some());
    trigger.sample(at, false, false, false, now + Duration::from_millis(310));
    assert!(trigger.center.is_none());
    trigger.sample(at, true, false, false, now);
    trigger.sample(moved, true, false, false, now);
    trigger.sample(moved, true, false, true, now);
    trigger.sample(at, true, false, false, now);
    assert!(trigger.center.is_none());
}
#[test]
fn native_popup_renders_and_hit_tests_agree() {
    use quick::popup::*;
    let fonts = fonts();
    let mut view = View {
        options: PREVIEW.to_vec(),
        hot: Some("png"),
        caption: "1 JPG".into(),
        hint: "Tab   1 / 3".into(),
        ..Default::default()
    };
    assert_eq!(target(pos2(172., 46.), &view.options), view.hot);
    assert_eq!(target(pos2(172., 172.), &view.options), None);
    for scale in [1., 1.5, 2.] {
        let img = render(&view, (SIZE * scale) as u32, &fonts).unwrap();
        assert_eq!(img.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(
            img.pixel((172. * scale) as u32, (30. * scale) as u32)
                .unwrap()
                .red(),
            117
        );
    }
    view.progress = Some(Meter::Percent(50));
    assert!(render(&view, SIZE as u32, &fonts).is_some())
}
#[test]
fn independent_quick_drop_respects_pins_and_multi_file_compatibility() {
    let mut prefs = Profile::default();
    prefs
        .order
        .insert("image".into(), vec!["avif".into(), "pdf".into()]);
    let engines = Engines::default();
    let mut files = vec![PathBuf::from("one.png")];
    assert_eq!(quick::choices(&files, &engines, &prefs)[0], "avif");
    files.push("two.pdf".into());
    files.push("three.wav".into());
    let options = quick::choices(&files, &engines, &prefs);
    assert!(!options.contains(&"avif") && !options.contains(&"pdf") && options.contains(&"zip"));
}

#[test]
fn explorer_drag_accepts_late_ctrl_and_stays_open_until_mouse_up() {
    use quick::{Pointer, Trigger};
    let now = Instant::now();
    let threshold = vec2(4., 4.);
    let mut trigger = Trigger::default();
    let mut input = Pointer {
        down: true,
        at: pos2(207., 38.),
        ..Default::default()
    };
    trigger.observe(input, threshold, now);
    input.at.x += 32.;
    trigger.observe(input, threshold, now);
    assert_eq!(trigger.center, None, "plain drags must pass through");
    input.modifier = true;
    trigger.observe(input, threshold, now);
    let center = input.at;
    assert_eq!(trigger.center, Some(center));
    input.at.y += 96.;
    input.modifier = false;
    trigger.observe(input, threshold, now + Duration::from_secs(5));
    assert_eq!(trigger.center, Some(center));
    input.down = false;
    trigger.observe(input, threshold, now + Duration::from_secs(6));
    assert_eq!(trigger.center, Some(center), "wait for an OLE drop");
    trigger.observe(input, threshold, now + Duration::from_secs(7));
    assert_eq!(trigger.center, None);
}
#[test]
fn quick_press_keeps_the_real_origin_and_ctrl_click_is_not_a_drag() {
    use quick::{Pointer, Trigger};
    let now = Instant::now();
    let threshold = vec2(4., 4.);
    let origin = pos2(-200., 315.);
    let mut input = Pointer {
        at: origin,
        press: Some(origin),
        down: true,
        modifier: true,
        ..Default::default()
    };
    let mut trigger = Trigger::default();
    trigger.observe(input, threshold, now);
    assert_eq!(trigger.center, None);
    // A fast movement between consecutive polls.
    input.at.x += 25.;
    trigger.observe(input, threshold, now);
    assert_eq!(trigger.center, Some(input.at));
    input.press = None;
    input.escape = true;
    trigger.observe(input, threshold, now);
    input.escape = false;
    input.at.x += 50.;
    trigger.observe(input, threshold, now);
    assert_eq!(
        trigger.center, None,
        "Esc must suppress the rest of this drag"
    );
}

#[test]
fn windows_press_retains_ctrl_and_survives_missing_poll() {
    use quick::{Pointer, Press, Trigger};
    let mut press = Press::default();
    let mut trigger = Trigger::default();
    let now = Instant::now();
    let at = pos2(-240., 380.);
    let threshold = vec2(4., 4.);
    // Ctrl was down at mouse-down, but up before the next button sample.
    press.begin(at, true, now);
    let mut input = Pointer {
        at,
        ..Default::default()
    };
    press.merge(&mut input, now);
    assert!(input.down && input.modifier);
    trigger.observe(input, threshold, now);
    assert!(trigger.center.is_none());
    let mut movement = Pointer {
        at: at + vec2(28., 0.),
        down: true,
        ..Default::default()
    };
    press.merge(&mut movement, now);
    trigger.observe(movement, threshold, now);
    assert_eq!(trigger.center, Some(movement.at));
    // A missed release cannot turn another pointer move into a Ctrl-drag.
    let mut idle = Pointer::default();
    press.merge(&mut idle, now + Duration::from_secs(2));
    assert!(!idle.down && !idle.modifier && idle.press.is_none());
}
#[test]
fn observer_can_open_wheel_even_if_poll_misses_the_movement() {
    use quick::{Pointer, Press, Trigger};
    let mut press = Press::default();
    let now = Instant::now();
    let mut trigger = Trigger::default();
    let center = pos2(350., 190.);
    press.begin(pos2(320., 190.), false, now);
    press.moved(center, now);
    let mut sample = Pointer::default();
    press.merge(&mut sample, now);
    trigger.observe(sample, vec2(4., 4.), now);
    assert_eq!(trigger.center, Some(center));
    trigger.cancel();
    trigger.show_at(center);
    assert_eq!(trigger.center, Some(center));
    assert!(trigger.flip(true));
    assert!(!trigger.flip(true));
}

#[test]
fn tray_wheel_hit_testing_leaves_center_rim_and_gaps_inactive() {
    use quick::popup::{SIZE, target};
    let center = pos2(SIZE * 0.5, SIZE * 0.5);
    // A hot sector must never stick when the pointer returns to the center.
    for count in 1..=8 {
        let options = &PREVIEW[..count];
        let step = std::f32::consts::TAU / count as f32;
        for (i, format) in options.iter().enumerate() {
            let angle = i as f32 * step - std::f32::consts::FRAC_PI_2;
            let radius = Vec2::angled(angle);
            assert_eq!(target(center + 124. * radius, options), Some(*format));
            assert_eq!(target(center, options), None);
            assert_eq!(target(center + 88. * radius, options), None);
            assert_eq!(target(center + 159. * radius, options), None);
            assert_eq!(target(center + 250. * radius, options), None);
            let gap = center + 124. * Vec2::angled(angle + step / 2.);
            assert_eq!(target(gap, options), None);
        }
    }
    assert_eq!(target(center + vec2(0., -120.), &[]), None);
}

#[test]
fn tray_animation_and_cache_follow_dpi_theme_and_hover() {
    use quick::popup::*;
    let levels: Vec<_> = (0..=100)
        .map(|t| opacity(Duration::from_millis(t)))
        .collect();
    assert!(levels[0] > 0 && levels[0] < 255);
    assert!(levels.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(levels[80], 255);
    let mut cache = Frames::default();
    let fonts = fonts();
    let mut view = View {
        options: PREVIEW.to_vec(),
        ..Default::default()
    };
    let size = SIZE as u32;
    let normal = cache.pixels(&view, size, &fonts).unwrap().as_ptr();
    view.hot = Some(PREVIEW[0]);
    let hot = cache.pixels(&view, size, &fonts).unwrap();
    let offset = 4 * (30 * size as usize + size as usize / 2);
    assert_eq!(&hot[offset..offset + 4], &[203, 107, 117, 255]);
    view.hot = None;
    assert_eq!(cache.pixels(&view, size, &fonts).unwrap().as_ptr(), normal);
    view.dark = true;
    let dark = cache.pixels(&view, size, &fonts).unwrap();
    assert_eq!(&dark[offset..offset + 4], &[80, 58, 55, 255]);
    let high_dpi = cache.pixels(&view, 2 * size, &fonts).unwrap();
    assert_eq!(high_dpi.len(), (2 * size as usize).pow(2) * 4);
}

#[test]
fn settings_and_quick_output_survive_relaunch_and_batch_overrides() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("prefs/settings.json");
    let folder = tmp.path().join("My files مصر");
    let one_time = tmp.path().join("Only this batch");
    fs::create_dir_all(&folder)?;
    let mut app = Desktop::new(vec![], Engines::default());
    app.save_path = Some(file.clone());
    app.prefs.accent = profile::Accent::Blue;
    app.dark = true;
    app.prefs.shortcuts.insert("zip".into(), "to-zip".into());
    app.set_destination(Some(folder.clone()));
    let source = tmp.path().join("sample.txt");
    fs::write(&source, b"Portable")?;
    app.add(vec![source.clone()]);
    app.settings.output = Some(one_time);
    app.save_profile();
    let saved = Profile::load(&file)?;
    assert_eq!(saved.accent, profile::Accent::Blue);
    assert!(saved.dark);
    assert_eq!(saved.quick("zip").output.as_deref(), Some(folder.as_path()));
    assert_eq!(saved.quick("rar").output.as_deref(), Some(folder.as_path()));
    app.launch(saved.quick("7z"), true);
    let ctx = Context::default();
    complete(&ctx, &mut app);
    assert!(folder.join("sample.7z").is_file());
    assert_eq!(app.settings.output, Some(folder));
    app.set_destination(None);
    assert!(Profile::load(&file)?.quick("7z").output.is_none());
    Ok(())
}

#[test]
fn settings_tabs_render_and_wheel_uses_the_selected_color() {
    use quick::popup::*;
    let ctx = Context::default();
    configure(&ctx);
    let mut app = Desktop::new(vec![], Engines::default());
    app.modal = Some(Dialog::General);
    for tab in [
        preferences::Tab::General,
        preferences::Tab::Appearance,
        preferences::Tab::Saving,
    ] {
        app.tab = tab;
        for dark in [true, false] {
            app.dark = dark;
            frame(&ctx, &mut app, vec![], vec![]);
            assert!(app.modal == Some(Dialog::General));
        }
    }
    let mut view = View {
        options: PREVIEW.to_vec(),
        hot: Some(PREVIEW[0]),
        ..Default::default()
    };
    let fonts = fonts();
    let mut cache = Frames::default();
    let size = SIZE as u32;
    let pos = 4 * (30 * size as usize + size as usize / 2);
    for key in [
        profile::Accent::Blue,
        profile::Accent::Teal,
        profile::Accent::Amber,
        profile::Accent::Rose,
        profile::Accent::Violet,
    ] {
        view.accent = key;
        let pixels = cache.pixels(&view, size, &fonts).unwrap();
        let color = Palette::new(false, key).accent;
        assert_eq!(
            &pixels[pos..pos + 4],
            &[color.b(), color.g(), color.r(), 255]
        );
    }
}

#[test]
fn wheel_supports_7z_and_rar_with_no_external_programs() {
    let engines = Engines::default();
    let prefs = Profile::default();
    let options = quick::choices(&["sample.txt".into(), "view.png".into()], &engines, &prefs);
    assert!(options.contains(&"7z") && options.contains(&"rar"));
    for (archive, other) in [("data.7Z", "rar"), ("data.RAR", "7z")] {
        let options = quick::choices(&[archive.into()], &engines, &prefs);
        assert_eq!(options.first(), Some(&"extract"));
        assert!(options.contains(&other));
    }
}

#[test]
fn empty_manual_target_is_a_compact_prompt_in_both_themes() {
    use quick::popup::*;
    let fonts = fonts();
    for dark in [false, true] {
        let view = View {
            dark,
            caption: "Drag files here".into(),
            hint: "Esc to close".into(),
            ..Default::default()
        };
        let pixels = render(&view, SIZE as u32, &fonts).unwrap();
        // Faint pixels still allow Explorer to deliver DragEnter at an edge.
        assert!(pixels.pixel(172, 40).unwrap().alpha() < 5);
        assert_eq!(pixels.pixel(172, 180).unwrap().alpha(), 255);
        assert_eq!(target(pos2(172., 180.), &[]), None);
    }
}

#[test]
fn progress_button_paint_and_hit_area_match_at_multiple_scales() {
    use quick::popup::*;
    let fonts = fonts();
    for dark in [true, false] {
        let mut view = View {
            dark,
            caption: "47%".into(),
            hint: "MP3".into(),
            progress: Some(Meter::Percent(47)),
            ..Default::default()
        };
        for meter in [Meter::Stopping, Meter::Error, Meter::Busy(4)] {
            view.progress = Some(meter);
            assert_eq!(view.can_cancel(), matches!(meter, Meter::Busy(_)));
            assert!(render(&view, SIZE as u32, &fonts).is_some());
        }
        view.progress = Some(Meter::Percent(47));
        for scale in [1., 1.25, 1.5, 2.] {
            let size = (SIZE * scale) as u32;
            let normal = render(&view, size, &fonts).unwrap();
            view.cancel_hot = true;
            let hot = render(&view, size, &fonts).unwrap();
            view.cancel_hot = false;
            for (x, y, inside) in [
                (172., 197., true),
                (134., 207., true),
                (172., 172., false),
                (130., 193., false),
            ] {
                let px = (x * scale) as u32;
                let py = (y * scale) as u32;
                assert_eq!(cancel_hit(pos2(px as f32, py as f32) / scale), inside);
                assert_eq!(normal.pixel(px, py) != hot.pixel(px, py), inside);
            }
        }
    }
}
