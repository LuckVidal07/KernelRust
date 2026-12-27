//! Confere, de dentro de um programa Windows, o que a camada promete.
//! Espera os argumentos "um dois". Sai com 0 se tudo estiver certo.
#![no_std]
#![no_main]
use programas_windows::*;

fn igual(texto: &[u16], esperado: &str) -> bool {
    esperado.encode_utf16().eq(texto.iter().copied())
}

fn heap() -> bool {
    // SAFETY: blocos usados dentro do tamanho pedido.
    unsafe {
        let h = GetProcessHeap();
        let mut blocos = [core::ptr::null_mut::<u8>(); 100];
        for (i, b) in blocos.iter_mut().enumerate() {
            *b = HeapAlloc(h, 0, 1000 + i);
            if b.is_null() {
                return false;
            }
            b.write_bytes(i as u8, 1000 + i);
        }
        let mut ok = true;
        for (i, b) in blocos.into_iter().enumerate() {
            let maior = HeapReAlloc(h, 0, b, 5000);
            ok &= !maior.is_null() && (0..1000 + i).all(|k| maior.add(k).read() == i as u8);
            ok &= HeapFree(h, 0, maior) != 0;
        }
        let zerado = HeapAlloc(h, 8, 3 << 20);
        ok && !zerado.is_null() && (0..3 << 20).all(|k| zerado.add(k).read() == 0) && HeapFree(h, 0, zerado) != 0
    }
}

fn virtual_memory() -> bool {
    // SAFETY: só toca páginas comprometidas.
    unsafe {
        let area = VirtualAlloc(core::ptr::null_mut(), 1 << 20, 0x2000, 4);
        let pagina = VirtualAlloc(area.add(0x5000), 10, 0x1000, 4);
        if area.is_null() || pagina != area.add(0x5000) {
            return false;
        }
        pagina.write_bytes(0xc3, 4096); // `ret`
        let mut antiga = 0;
        let ok = VirtualProtect(pagina, 4096, 0x20, &mut antiga) != 0 && antiga == 4;
        core::mem::transmute::<*mut u8, extern "system" fn()>(pagina)();
        ok && VirtualFree(area, 0, 0x8000) != 0
    }
}

fn modules() -> bool {
    // SAFETY: textos terminados em zero.
    unsafe {
        let k = LoadLibraryA(c"KERNEL32".as_ptr().cast());
        let f = GetProcAddress(k, c"GetCurrentProcessId".as_ptr().cast());
        if k == 0 || f == 0 || GetModuleHandleW(core::ptr::null()) == 0 {
            return false;
        }
        let pid: extern "system" fn() -> u32 = core::mem::transmute(f);
        pid() == GetCurrentProcessId()
            && GetProcAddress(k, c"NaoExiste".as_ptr().cast()) == 0
            && GetLastError() == 127
            && LoadLibraryA(c"naoexiste.dll".as_ptr().cast()) == 0
            && GetLastError() == 126
    }
}

fn clock() -> bool {
    // SAFETY: variáveis locais.
    unsafe {
        let antes = GetTickCount64();
        Sleep(50);
        let passou = GetTickCount64() - antes;
        let mut agora = 0;
        GetSystemTimeAsFileTime(&mut agora);
        (40..5000).contains(&passou) && agora > 133_485_408_000_000_000 // 1/1/2024
    }
}

fn tls_and_files() -> bool {
    let nome = [b'x' as u16, 0];
    // SAFETY: idem.
    unsafe {
        let i = TlsAlloc();
        TlsSetValue(i, 77);
        TlsGetValue(i) == 77
            && CreateFileW(nome.as_ptr(), 0x8000_0000, 0, 0, 3, 0, 0) == usize::MAX
            && GetLastError() == 2
    }
}

fn float() -> bool {
    let soma: f64 = (1..=1000).map(|i| 1.0 / f64::from(core::hint::black_box(i))).sum();
    (soma - 7.485470860550345).abs() < 1e-12
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let testes: [(&str, bool); 7] = [
        ("argumentos", igual(arguments(), "um dois")),
        ("heap", heap()),
        ("memória virtual", virtual_memory()),
        ("DLLs", modules()),
        ("relógio", clock()),
        ("TLS e arquivos", tls_and_files()),
        ("ponto flutuante", float()),
    ];
    let mut falhas = 0;
    for (nome, ok) in testes {
        if !ok {
            println!("         teste.exe: falhou em {nome}");
            falhas += 1;
        }
    }
    falhas
}
