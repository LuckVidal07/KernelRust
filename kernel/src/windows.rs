//! Liga o sistema de janelas (`crates/desktop`) à tela, ao teclado, ao mouse e aos programas.
//!
//! Enquanto há janelas, a tela é montada em memória comum e só o que mudou vai ao vídeo,
//! seja o do firmware ou o da placa virtual. Quem monta é a tarefa 0, quando está à toa.

use crate::arch::{cores, input, timer};
use crate::mm::space::AddressSpace;
use crate::sync::Mutex;
use crate::{area, console, process};
use abi::Memory;
use abi::window::{Rect, WindowError};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use desktop::{Desktop, Key};

struct State {
    desktop: Desktop,
    /// Cópia da tela. Vazia enquanto ela é toda do console.
    back: Vec<u32>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// Há janelas na tela.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Algo mudou, e a tarefa 0 precisa rodar logo.
static WAITING: AtomicBool = AtomicBool::new(false);

type Res<T> = Result<T, WindowError>;

pub fn init() {
    if let Some((w, h)) = console::screen_size() {
        *STATE.lock() = Some(State { desktop: Desktop::new(w as i32, h as i32), back: Vec::new() });
    }
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// A tarefa 0 deve passar na frente das outras? No máximo uma vez por tique, porque ela pode
/// estar esperando justamente por uma das outras.
pub fn urgent() -> bool {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let wanted = WAITING.load(Ordering::Relaxed) || active() && input::has_events();
    wanted && LAST.swap(timer::ticks(), Ordering::Relaxed) != timer::ticks()
}

/// Executa `f` com as janelas e acorda as threads que receberam algo.
pub fn with<R>(f: impl FnOnce(&mut Desktop) -> Res<R>) -> Res<R> {
    let (result, awake) = {
        let mut state = STATE.lock();
        let desktop = &mut state.as_mut().ok_or(WindowError::Unsupported)?.desktop;
        let result = f(desktop);
        if desktop.is_dirty() || desktop.visible() != active() {
            WAITING.store(true, Ordering::Relaxed);
            // Quem monta a tela roda no primeiro núcleo. Se ele não dorme, vê isto no próximo
            // tique.
            if cores::me() != 0 {
                cores::wake(0);
            }
        }
        (result, desktop.take_awake())
    };
    awake.into_iter().for_each(process::wake);
    result
}

/// Põe ou tira a barra de tarefas. `false` se não há tela.
pub fn set_bar(on: bool) -> bool {
    console::reserve(if on { desktop::BAR as u32 } else { 0 });
    with(|d| {
        if on {
            d.start_bar()
        } else {
            d.stop_bar()
        }
        Ok(())
    })
    .is_ok()
}

/// Há alguma janela de programa à vista?
pub fn any() -> bool {
    with(|d| Ok(d.any())).unwrap_or(false)
}

pub fn notice_open() -> bool {
    with(|d| Ok(d.notice_open())).unwrap_or(false)
}

pub fn close_notice() {
    let _ = with(|d| {
        d.close_notice();
        Ok(())
    });
}

/// A próxima janela deste processo recebe o teclado.
pub fn expect(pid: u32) {
    let _ = with(|d| {
        d.expect(pid);
        Ok(())
    });
}

pub fn show_console() {
    let _ = with(|d| {
        d.show_console();
        Ok(())
    });
}

/// Uma thread vai terminar.
pub fn end_thread(thread: u32) {
    let _ = with(|d| {
        d.end_thread(thread);
        Ok(())
    });
}

/// Copia pontos da memória de um programa para uma janela dele.
pub fn present(space: &mut AddressSpace, pid: u32, window: u32, area: Rect, from: u64, stride: u32) -> Res<()> {
    let start =
        |x: i32, y: i32| from.checked_add((y as u64 * u64::from(stride) + x as u64) * 4).ok_or(WindowError::BadAddress);
    // Os pontos podem estar em um arquivo mapeado, e esperar o disco com a trava das janelas
    // pararia os outros programas.
    let own = with(|d| d.info(pid, window))?.area;
    let inside = area.meet(&Rect::new(0, 0, own.w, own.h));
    for y in inside.y..inside.bottom() {
        space.prepare(start(inside.x - area.x, y - area.y)?, inside.w as u64 * 4);
    }
    with(|d| {
        d.present(pid, window, area, |x, y, row| {
            let at = start(x, y)?;
            // SAFETY: os mesmos bytes; todo valor é um `u32` válido.
            let bytes = unsafe { core::slice::from_raw_parts_mut(row.as_mut_ptr().cast(), row.len() * 4) };
            space.read(at, bytes).map_err(|_| WindowError::BadAddress)
        })
    })
}

/// Entrega teclas e cliques e refaz o que mudou na tela. Chamada só pela tarefa 0.
pub fn update() {
    area::update();
    WAITING.store(false, Ordering::Relaxed);
    let _ = with(|d| {
        while let Some(event) = input::next_event() {
            match event {
                input::Event::Key { code, down, ch } => {
                    if d.key(code, down, ch) == Key::Console
                        && down
                        && let Some(c) = ch
                    {
                        input::text(c);
                    }
                }
                // Sem janelas não há ponteiro.
                input::Event::Mouse { dx, dy, wheel, buttons } if active() => d.mouse(dx, dy, wheel, buttons),
                input::Event::Mouse { .. } => {}
            }
        }
        Ok(())
    });
    let mut state = STATE.lock();
    let Some(State { desktop, back }) = state.as_mut() else { return };
    let visible = desktop.visible();
    let (w, h) = desktop.size();
    if visible && !active() {
        let count = w as usize * h as usize;
        if back.try_reserve_exact(count).is_err() {
            return;
        }
        back.resize(count, 0);
        console::hide(true);
        desktop.background_changed(Rect::new(0, 0, w, h));
    } else if !visible && active() {
        *back = Vec::new();
        console::hide(false);
    }
    ACTIVE.store(visible, Ordering::Relaxed);
    input::TO_WINDOWS.store(visible, Ordering::Relaxed);
    if visible {
        if let Some((first, end)) = console::take_hidden() {
            desktop.background_changed(Rect::new(0, first as i32, w, (end - first) as i32));
        }
        for r in desktop.compose(back, console::paint) {
            console::copy(back, &r);
        }
    }
    WAITING.store(false, Ordering::Relaxed);
}

// ---- para o autoteste ----

/// Cor de um ponto da tela, depois de atualizá-la.
pub fn pixel(x: i32, y: i32) -> Option<u32> {
    update();
    let state = STATE.lock();
    let s = state.as_ref()?;
    s.back.get(y as usize * s.desktop.size().0 as usize + x as usize).copied()
}

/// Leva o ponteiro a um ponto e aperta ou solta botões, como o mouse faria.
pub fn point(x: i32, y: i32, buttons: u8) {
    let _ = with(|d| {
        let now = d.desk(0);
        input::mouse(x - now.x, y - now.y, 0, buttons);
        Ok(())
    });
    update();
}

pub fn menu_open() -> bool {
    with(|d| Ok(d.menu_open())).unwrap_or(false)
}

/// A janela em uso tem este título?
pub fn title_seen(title: &str) -> bool {
    with(|d| Ok(d.focused_title() == Some(title))).unwrap_or(false)
}

pub fn count() -> usize {
    with(|d| Ok(d.count())).unwrap_or(0)
}
