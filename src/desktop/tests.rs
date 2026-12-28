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
    assert!(!app.dark);
}
#[test]
fn direct_drop_uses_incoming_formats() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("data.csv");
    fs::write(&src, "id,name\n1,Ada\n").unwrap();
    let ctx = Context::default();
    configure(&ctx);
    let mut app = Desktop::new(vec![], Engines::default());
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
