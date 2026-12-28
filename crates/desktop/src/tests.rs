use crate::*;

const ME: Owner = Owner { process: 1, thread: 10 };
const OTHER: Owner = Owner { process: 2, thread: 20 };
const LEFT: u8 = buttons::LEFT;

fn window(d: &mut Desktop, owner: Owner, area: Rect) -> u32 {
    let o = Options { area, frame: true, resizable: true, show: Show::Normal, activate: true, ..Options::default() };
    let id = d.create(owner, o).unwrap();
    while d.next(owner.thread).is_some() {}
    id
}
fn paint(d: &mut Desktop, w: u32, color: u32) {
    let a = d.windows[d.find(w).unwrap()].area;
    let process = d.window(w).unwrap().owner.process;
    d.present(process, w, Rect::new(0, 0, a.w, a.h), |_, _, row| {
        row.fill(color);
        Ok(())
    })
    .unwrap();
}
fn go(d: &mut Desktop, x: i32, y: i32, buttons: u8) {
    let (dx, dy) = (x - d.at.0, y - d.at.1);
    d.mouse(dx, dy, 0, buttons);
}
fn click(d: &mut Desktop, x: i32, y: i32) {
    go(d, x, y, 0);
    go(d, x, y, LEFT);
    go(d, x, y, 0);
}
fn events(d: &mut Desktop, thread: u32) -> Vec<Event> {
    core::iter::from_fn(|| d.next(thread)).map(|e| e.1).collect()
}
fn area(d: &Desktop, w: u32) -> Rect {
    d.window(w).unwrap().area
}

#[test]
fn draws_only_what_changed_and_in_order() {
    let mut d = Desktop::new(640, 480);
    let mut screen = vec![7; 640 * 480];
    let a = window(&mut d, ME, Rect::new(100, 100, 200, 100));
    let b = window(&mut d, OTHER, Rect::new(200, 150, 200, 100));
    paint(&mut d, a, 0xaa);
    paint(&mut d, b, 0xbb);
    let at = |s: &[u32], x: usize, y: usize| s[y * 640 + x];
    d.background_changed(Rect::new(0, 0, 640, 480));
    d.compose(&mut screen, |c| c.fill(&Rect::new(0, 0, 640, 480), 1));
    assert_eq!(
        [at(&screen, 0, 0), at(&screen, 110, 110), at(&screen, 210, 160), at(&screen, 390, 240)],
        [1, 0xaa, 0xbb, 0xbb]
    );
    // Sem mudanças, nada é refeito; uma pequena não refaz a tela.
    assert!(d.compose(&mut screen, |_| panic!("nada mudou")).is_empty());
    d.present(1, a, Rect::new(5, 5, 2, 2), |_, _, r| {
        r.fill(0xcc);
        Ok(())
    })
    .unwrap();
    assert_eq!(d.compose(&mut screen, |_| panic!("coberto")), [Rect::new(105, 105, 2, 2)]);
    assert_eq!((at(&screen, 105, 105), at(&screen, 107, 105)), (0xcc, 0xaa));
    // O que passa da janela é cortado, e a origem acompanha o corte.
    let mut seen = vec![];
    d.present(1, a, Rect::new(-3, 98, 10, 10), |x, y, r| {
        seen.push((x, y, r.len()));
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, [(3, 0, 7), (3, 1, 7)]);
    assert_eq!(d.present(1, b, Rect::default(), |_, _, _| Ok(())), Err(WindowError::Invalid));
}

#[test]
fn input_goes_only_to_the_window_it_was_meant_for() {
    let mut d = Desktop::new(640, 480);
    let a = window(&mut d, ME, Rect::new(100, 100, 100, 100));
    // O segundo programa abre uma janela, mas não toma o teclado do primeiro.
    let b = window(&mut d, OTHER, Rect::new(300, 100, 100, 100));
    assert_eq!(d.focus, Some(a));
    assert_eq!(d.key(0x1e, true, Some('a')), Key::Done);
    assert_eq!(d.key(0x1e, true, Some('a')), Key::Done);
    let key = |down, repeat, ch| Event::Key { code: 0x1e, down, repeat, ch, modifiers: 0 };
    assert_eq!(events(&mut d, 10), [key(true, false, Some('a')), key(true, true, Some('a'))]);
    assert_eq!(events(&mut d, 20), []);
    assert_eq!(d.desk(2).focus, 0);
    // Um clique muda o teclado de dono e solta as teclas presas.
    go(&mut d, 310, 110, 0);
    go(&mut d, 310, 110, LEFT);
    assert_eq!(events(&mut d, 10), [key(false, false, None), Event::Focus(false)]);
    let e = events(&mut d, 20);
    assert!(
        matches!(
            e[..],
            [Event::Mouse { x: 10, y: 10, buttons: 0, .. }, Event::Focus(true), Event::Mouse { buttons: LEFT, .. }]
        ),
        "{e:?}"
    );
    // Soltar uma tecla apertada antes não chega à janela nova.
    d.key(0x1e, false, None);
    // Com o botão apertado, o mouse continua dela mesmo fora.
    go(&mut d, 5, 5, LEFT);
    go(&mut d, 6, 6, 0);
    let e = events(&mut d, 20);
    assert!(
        matches!(
            e[..],
            [
                Event::Mouse { x: -295, y: -95, buttons: LEFT, .. },
                Event::Mouse { x: -294, buttons: 0, .. },
                Event::Leave
            ]
        ),
        "{e:?}"
    );
    // No fundo, o teclado é do console.
    click(&mut d, 5, 300);
    assert_eq!(d.key(0x1e, true, Some('a')), Key::Console);
    assert_eq!(events(&mut d, 10), []);
    // Com o teclado no console, um programa pode pedi-lo; de outro programa, não.
    d.change(1, a, Change::Activate).unwrap();
    assert_eq!(d.focus, Some(a));
    d.change(2, b, Change::Activate).unwrap();
    assert_eq!(d.focus, Some(a));
    assert_eq!(d.change(2, a, Change::Activate), Err(WindowError::Invalid));
}

#[test]
fn frames_move_resize_and_close() {
    let mut d = Desktop::new(800, 600);
    let a = window(&mut d, ME, Rect::new(100, 100, 300, 200));
    // Pela barra de título.
    go(&mut d, 150, 90, 0);
    go(&mut d, 150, 90, LEFT);
    go(&mut d, 200, 140, LEFT);
    go(&mut d, 200, 140, 0);
    assert_eq!(area(&d, a), Rect::new(150, 150, 300, 200));
    // Pelo canto de baixo, à direita, e pela esquerda, sem mover a direita.
    go(&mut d, 453, 353, 0);
    assert_eq!(d.shape, Pointer::Falling);
    go(&mut d, 453, 353, LEFT);
    go(&mut d, 503, 373, LEFT);
    go(&mut d, 503, 373, 0);
    assert_eq!(area(&d, a), Rect::new(150, 150, 350, 220));
    go(&mut d, 146, 250, 0);
    assert_eq!(d.shape, Pointer::Horizontal);
    go(&mut d, 146, 250, LEFT);
    go(&mut d, 700, 250, LEFT);
    go(&mut d, 700, 250, 0);
    assert_eq!(area(&d, a), Rect::new(380, 150, 120, 220));
    // Só a última posição fica na fila, e o conteúdo tem o tamanho certo.
    assert_eq!(d.windows[0].pixels.len(), 120 * 220);
    let sizes = events(&mut d, 10).iter().filter(|e| matches!(e, Event::Area(_))).count();
    assert!(sizes <= 5, "{sizes}");
    // Maximizar e voltar, minimizar e voltar pela barra que sobrou.
    let bar = d.windows[0].outer();
    click(&mut d, bar.right() - BUTTON - 5, bar.y + 10);
    assert_eq!(area(&d, a), Rect::new(1, 28, 798, 571));
    click(&mut d, 800 - BUTTON - 5, 10);
    assert_eq!(area(&d, a), Rect::new(380, 150, 120, 220));
    click(&mut d, bar.right() - 2 * BUTTON - 5, bar.y + 10);
    assert!((d.windows[0].show, d.focus) == (Show::Minimized, None) && d.visible());
    click(&mut d, 700, 15);
    assert!((d.windows[0].show, d.focus) == (Show::Normal, Some(a)));
    events(&mut d, 10);
    // Fechar só avisa. Quem solta o botão fora desiste.
    go(&mut d, bar.right() - 5, bar.y + 10, 0);
    go(&mut d, bar.right() - 5, bar.y + 10, LEFT);
    go(&mut d, 10, 500, LEFT);
    go(&mut d, 10, 500, 0);
    assert!(!events(&mut d, 10).contains(&Event::Close));
    click(&mut d, bar.right() - 5, bar.y + 10);
    assert!(events(&mut d, 10).contains(&Event::Close));
    d.key(0x38, true, None);
    d.key(F4, true, None);
    assert!(events(&mut d, 10).contains(&Event::Close));
    d.end_process(1);
    assert!(d.count() == 0 && d.focus.is_none() && !d.visible());
}

#[test]
fn alt_tab_reaches_everything() {
    let mut d = Desktop::new(640, 480);
    let a = window(&mut d, ME, Rect::new(10, 50, 100, 100));
    let b = window(&mut d, OTHER, Rect::new(10, 50, 100, 100));
    d.change(2, b, Change::Show(Show::Minimized, false)).unwrap();
    d.key(0x38, true, None);
    let mut seen = vec![];
    for _ in 0..3 {
        assert_eq!(d.key(TAB, true, Some('\t')), Key::Done);
        seen.push(d.focus);
    }
    assert_eq!(seen, [Some(b), None, Some(a)]);
    assert_eq!(d.window(b).unwrap().show, Show::Normal);
}

#[test]
fn limits_hold() {
    let mut d = Desktop::new(640, 480);
    let o = |w, h| Options { area: Rect::new(i32::MIN, i32::MAX, w, h), show: Show::Normal, ..Options::default() };
    let big = d.create(ME, o(i32::MAX, i32::MAX)).unwrap();
    assert_eq!(area(&d, big).w, 1280);
    assert_eq!(d.create(ME, o(i32::MAX, i32::MAX)), Err(WindowError::Limit));
    // Os limites de um programa não atingem o outro.
    assert!(d.create(OTHER, o(100, 100)).is_ok());
    for _ in 1..MAX_PER_PROCESS {
        d.create(ME, o(-5, 0)).unwrap();
    }
    assert_eq!(d.create(ME, o(1, 1)), Err(WindowError::Limit));
    // Uma fila que ninguém lê para de crescer, mas ainda aceita recados.
    d.change(1, big, Change::Activate).unwrap();
    for i in 0..5000u16 {
        d.key(i % 80 + 100, i % 160 < 80, None);
    }
    assert!(d.queues[&10].len() <= MAX_INPUT);
    let posted = Event::Posted { message: 1, a: 2, b: 3 };
    d.post(10, big, posted).unwrap();
    assert_eq!(d.queues[&10].back(), Some(&(big, posted)));
    while d.post(10, big, posted).is_ok() {}
    assert_eq!(d.queues[&10].len(), MAX_EVENTS);
    d.end_thread(10);
    assert!(d.queues.len() == 1 && d.windows.len() == 1);
    d.mouse(i32::MAX, i32::MIN, i32::MAX, 0xff);
    d.mouse(i32::MIN, i32::MAX, 0, 0);
}

/// Pedidos ao acaso não podem parar o kernel nem deixar a tela diferente do que seria
/// redesenhada por inteiro.
#[test]
fn random_use_keeps_the_screen_right() {
    let mut seed = 99u64;
    let mut rnd = |n: i32| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) % n as u64) as i32
    };
    let mut d = Desktop::new(320, 240);
    let mut screen = vec![0; 320 * 240];
    let back = |c: &mut Canvas| c.fill(&Rect::new(0, 0, 320, 240), 5);
    d.background_changed(Rect::new(0, 0, 320, 240));
    let mut now = 0;
    for step in 0..20_000 {
        let owner = if rnd(2) == 0 { ME } else { OTHER };
        let id = d.last_id - rnd(6).min(d.last_id as i32) as u32;
        let r = Rect::new(rnd(400) - 50, rnd(300) - 50, rnd(200), rnd(150));
        let show = [Show::Normal, Show::Hidden, Show::Minimized, Show::Maximized][rnd(4) as usize];
        match rnd(12) {
            0 => {
                let (frame, resizable, above) = (rnd(3) > 0, rnd(2) > 0, rnd(4) == 0);
                let title = "título de teste".into();
                let _ =
                    d.create(owner, Options { area: r, frame, resizable, above, show, title, ..Options::default() });
            }
            1 if d.windows.len() > 4 => _ = d.destroy(owner.process, id),
            2 => _ = d.change(owner.process, id, Change::Show(show, rnd(2) > 0)),
            3 => _ = d.change(owner.process, id, Change::Area(r)),
            4 => _ = d.change(owner.process, id, Change::Style(rnd(2) > 0, rnd(2) > 0, rnd(2) > 0)),
            5 => _ = d.change(owner.process, id, Change::Activate),
            6 => {
                let c = rnd(0xffffff) as u32;
                _ = d.present(owner.process, id, r, |_, _, row| {
                    row.fill(c);
                    Ok(())
                });
            }
            7 => _ = d.key([0x38, TAB, F4, 0x1e][rnd(4) as usize], rnd(2) > 0, None),
            8 => now = [0, LEFT, 2, 0][rnd(4) as usize],
            _ => d.mouse(rnd(161) - 80, rnd(121) - 60, 0, now),
        }
        d.compose(&mut screen, back);
        if step % 10 == 0 {
            let mut whole = vec![9; 320 * 240];
            d.background_changed(Rect::new(0, 0, 320, 240));
            d.compose(&mut whole, back);
            assert!(screen == whole, "passo {step}");
        }
        for t in [10, 20] {
            while d.next(t).is_some() {}
        }
    }
}

#[test]
fn a_click_keeps_its_place() {
    let mut d = Desktop::new(640, 480);
    let w = window(&mut d, ME, Rect::new(100, 100, 300, 200));
    go(&mut d, 110, 110, 0);
    go(&mut d, 120, 120, LEFT);
    // Sem ninguém lendo a fila, só os movimentos seguidos se juntam.
    [130, 140, 150].into_iter().for_each(|x| go(&mut d, x, 120, LEFT));
    go(&mut d, 150, 120, 0);
    [160, 170].into_iter().for_each(|x| go(&mut d, x, 120, 0));
    let all = events(&mut d, ME.thread);
    let mouse = all.iter().filter_map(|e| match e {
        Event::Mouse { x, buttons, .. } => Some((*x, *buttons)),
        _ => None,
    });
    assert_eq!(mouse.collect::<Vec<_>>(), [(10, 0), (20, LEFT), (50, LEFT), (50, 0), (70, 0)]);
    assert_eq!(area(&d, w).x, 100);
}

#[test]
fn every_border_resizes() {
    // Um ponto para fora, a própria borda e, em cima, as primeiras linhas do título.
    for (x, y, dx, dy, expected) in [
        (98, 200, 20, 5, Rect::new(120, 100, 280, 200)),
        (99, 200, 20, 5, Rect::new(120, 100, 280, 200)),
        (400, 200, 20, 5, Rect::new(100, 100, 320, 200)),
        (250, 300, 20, 5, Rect::new(100, 100, 300, 205)),
        (250, 73, 20, 5, Rect::new(100, 105, 300, 195)),
        (400, 300, 20, 5, Rect::new(100, 100, 320, 205)),
    ] {
        let mut d = Desktop::new(640, 480);
        let w = window(&mut d, ME, Rect::new(100, 100, 300, 200));
        go(&mut d, x, y, 0);
        go(&mut d, x, y, LEFT);
        go(&mut d, x + dx, y + dy, LEFT);
        assert_eq!(area(&d, w), expected, "a partir de {x}, {y}");
    }
}

#[test]
fn passive_windows_never_take_the_keyboard() {
    let mut d = Desktop::new(640, 480);
    let main = window(&mut d, ME, Rect::new(100, 100, 300, 200));
    let area = Rect::new(120, 120, 50, 50);
    let menu =
        d.create(ME, Options { area, above: true, passive: true, show: Show::Normal, ..Options::default() }).unwrap();
    go(&mut d, 130, 130, 0);
    go(&mut d, 130, 130, LEFT);
    go(&mut d, 130, 130, 0);
    assert_eq!(d.focus, Some(main));
    // Alt+Tab vai ao console e volta à janela, sem parar no menu.
    d.next_window();
    assert_eq!(d.focus, None);
    d.next_window();
    assert_eq!(d.focus, Some(main));
    assert!(d.window(menu).is_some());
}

fn with_bar() -> Desktop {
    let mut d = Desktop::new(1280, 800);
    d.start_bar();
    d
}
fn entries() -> Vec<Entry> {
    let e = |title: &str, heading| Entry { title: title.into(), heading };
    vec![
        e("Programas", true),
        e("Calculadora", false),
        e("Relógio", false),
        e("Computador", true),
        e("Desligar", false),
    ]
}
fn tap(d: &mut Desktop, code: u16, ch: Option<char>) {
    d.key(code, true, ch);
    d.key(code, false, None);
}
const WIN: u16 = 0xe05b;
const DOWN: u16 = 0xe050;
const ENTER: u16 = 0x1c;

#[test]
fn bar_lists_windows_and_leaves_room() {
    let mut d = with_bar();
    let a = window(&mut d, ME, Rect::new(100, 100, 200, 100));
    let b = window(&mut d, OTHER, Rect::new(200, 150, 200, 100));
    d.focus = Some(a);
    d.change(1, a, Change::Show(Show::Maximized, true)).unwrap();
    assert_eq!(area(&d, a).bottom() + BORDER, 800 - BAR);
    let at = |d: &Desktop, id| d.slots().iter().find(|s| s.0 == Spot::Window(id)).unwrap().1;
    // O botão da que está em uso a minimiza; o de outra a traz para a frente.
    let (ra, rb) = (at(&d, a), at(&d, b));
    click(&mut d, rb.x + 5, rb.y + 5);
    assert_eq!(d.focus, Some(b));
    click(&mut d, rb.x + 5, rb.y + 5);
    assert_eq!((d.window(b).unwrap().show, d.focus), (Show::Minimized, None));
    click(&mut d, ra.x + 5, ra.y + 5);
    assert_eq!(d.focus, Some(a));
    // Nada do que acontece na barra chega aos programas.
    assert!(events(&mut d, 10).iter().chain(&events(&mut d, 20)).all(|e| !matches!(e, Event::Mouse { .. })));
    let console = d.slots()[1].1;
    click(&mut d, console.x + 5, console.y + 5);
    assert!(d.windows.iter().all(|w| w.show == Show::Minimized) && d.focus.is_none());
}

#[test]
fn full_screen_window_hides_the_bar() {
    let mut d = with_bar();
    let o = Options { area: d.screen, show: Show::Normal, activate: true, ..Options::default() };
    let game = d.create(ME, o).unwrap();
    go(&mut d, 40, 790, 0);
    assert_eq!(d.hover, Some((game, Part::Client)));
    let mut screen = vec![0; 1280 * 800];
    paint(&mut d, game, 0x12_3456);
    d.compose(&mut screen, |_| {});
    assert_eq!(screen[799 * 1280], 0x12_3456);
    // Sem o teclado, ela não esconde mais a barra.
    d.set_focus(None);
    go(&mut d, 41, 790, 0);
    assert_eq!(d.hover, Some((0, Part::System(Spot::Start))));
}

#[test]
fn menu_filters_and_answers_to_the_keyboard() {
    let mut d = with_bar();
    let w = window(&mut d, ME, Rect::new(100, 100, 200, 100));
    tap(&mut d, WIN, None);
    assert_eq!(d.take_requests(), [Request::Menu]);
    d.open_menu(entries());
    tap(&mut d, DOWN, None);
    tap(&mut d, DOWN, None); // pula o título do grupo
    tap(&mut d, ENTER, Some('\n'));
    assert_eq!((d.take_requests(), d.menu_open()), (vec![Request::Choose(4)], false));
    // Sem acento e em qualquer posição.
    d.open_menu(entries());
    tap(&mut d, 0x26, Some('L'));
    tap(&mut d, 0x18, Some('o'));
    tap(&mut d, ENTER, Some('\n'));
    assert_eq!(d.take_requests(), [Request::Choose(2)]);
    // O que não é item é uma linha a executar.
    d.open_menu(entries());
    "ola.exe x".chars().for_each(|c| tap(&mut d, 0, Some(c)));
    tap(&mut d, ENTER, Some('\n'));
    assert_eq!(d.take_requests(), [Request::Run("ola.exe x".into())]);
    // Nada disso foi visto pela janela, que continua com o teclado.
    assert_eq!((events(&mut d, 10).len(), d.focus), (0, Some(w)));
    // Win com outra tecla não abre o menu.
    d.key(WIN, true, None);
    tap(&mut d, 0x20, Some('d'));
    d.key(WIN, false, None);
    assert!(d.take_requests().is_empty() && d.focus.is_none());
}

#[test]
fn notice_waits_before_taking_clicks() {
    let mut d = with_bar();
    d.open_notice("Um programa quer algo", Some("Permitir".into()), "Agora não".into());
    let area = d.notice_area().unwrap();
    let yes = d.choices(&area).find(|c| c.0).unwrap().1;
    click(&mut d, yes.x + 5, yes.y + 5);
    assert!(d.notice_open() && d.take_requests().is_empty());
    d.ready_notice();
    click(&mut d, yes.x + 5, yes.y + 5);
    assert_eq!((d.take_requests(), d.notice_open()), (vec![Request::Answer(true)], false));
}

#[test]
fn only_a_program_just_opened_takes_the_keyboard() {
    let mut d = with_bar();
    let a = window(&mut d, ME, Rect::new(100, 100, 200, 100));
    window(&mut d, OTHER, Rect::new(200, 150, 200, 100));
    assert_eq!(d.focus, Some(a));
    d.expect(OTHER.process);
    let b = window(&mut d, OTHER, Rect::new(200, 150, 200, 100));
    assert_eq!(d.focus, Some(b));
    // Quem voltou a digitar não perde o teclado.
    d.expect(ME.process);
    tap(&mut d, 0x1e, Some('a'));
    window(&mut d, ME, Rect::new(100, 100, 200, 100));
    assert_eq!(d.focus, Some(b));
}

#[test]
fn long_text_breaks_into_lines() {
    let lines = bar::wrap("um caminho /muito/comprido/mesmo\nfim", 12);
    assert_eq!(lines, ["um caminho", "/muito/compr", "ido/mesmo", "fim"]);
}

#[test]
fn volume_is_changed_from_the_bar() {
    let mut d = with_bar();
    assert!(d.slots().iter().all(|s| s.0 != Spot::Volume), "sem som, a régua não aparece");
    d.set_sound(Some((50, false)));
    let place = |d: &Desktop, spot| d.slots().into_iter().find(|s| s.0 == spot).unwrap().1;
    let (speaker, ruler) = (place(&d, Spot::Speaker), place(&d, Spot::Volume));
    assert!(ruler.right() <= 1280 - 156 && speaker.right() <= ruler.x);
    // Arrasta a régua até depois do fim: não passa de 100, e nada clicado no caminho.
    go(&mut d, ruler.x, ruler.y + 10, 0);
    go(&mut d, ruler.x, ruler.y + 10, LEFT);
    go(&mut d, ruler.right() + 90, ruler.y - 200, LEFT);
    go(&mut d, ruler.right() + 90, ruler.y - 200, 0);
    assert_eq!(d.take_requests(), [Request::Volume(0, false), Request::Volume(100, false)]);
    go(&mut d, ruler.x, ruler.y - 200, 0);
    assert!(d.take_requests().is_empty(), "solta, não segue mais o ponteiro");
    click(&mut d, speaker.x + 5, speaker.y + 5);
    assert_eq!(d.take_requests(), [Request::Volume(100, true)]);
    d.mouse(0, 0, -1, 0);
    d.mouse(0, 0, 1, 0);
    assert_eq!(d.take_requests(), [Request::Volume(95, true), Request::Volume(100, false)]);
    // As teclas de volume valem com qualquer janela em uso, que não as vê.
    window(&mut d, ME, Rect::new(100, 100, 200, 100));
    events(&mut d, ME.thread);
    for code in [0xe020, 0xe02e, 0xe030] {
        tap(&mut d, code, None);
    }
    assert_eq!(d.take_requests(), [Request::Volume(100, true), Request::Volume(95, true), Request::Volume(100, false)]);
    assert!(events(&mut d, ME.thread).is_empty());
}
