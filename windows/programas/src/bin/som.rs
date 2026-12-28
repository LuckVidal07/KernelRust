//! Toca um arquivo WAV (`som musica.wav`), ou confere o som do sistema: `som teste` toca notas
//! por todos os caminhos que os programas usam, e `som nenhum` espera um computador sem som.
#![no_std]
#![no_main]

extern crate alloc;
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::sync::atomic::{AtomicU32, Ordering};
use programas_windows::{arguments, println};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::{MM_WOM_DONE, MMSYSERR_NODRIVER, MMTIME, TIME_SAMPLES};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::core::{BOOL, GUID, Interface, PCWSTR};

/// A crate `windows` a espera da biblioteca C, que estes programas não usam.
#[unsafe(no_mangle)]
unsafe extern "C" fn wcslen(p: *const u16) -> usize {
    // SAFETY: contrato de `wcslen`.
    (0..).take_while(|&i| unsafe { p.add(i).read() } != 0).count()
}

type Res<T = ()> = Result<T, windows::core::Error>;

const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

/// Uma nota contínua: o valor da amostra `i`, em ponto fixo e sem funções de biblioteca.
struct Note {
    rate: u32,
    hz: u32,
}
impl Note {
    fn at(&self, i: u32) -> f32 {
        let turn = (u64::from(i) * u64::from(self.hz) % u64::from(self.rate)) as f32 / self.rate as f32;
        // Aproximação de Bhaskara para o seno: erro menor que 0,2%.
        let (x, sign) = if turn < 0.5 { (turn * 2.0, 0.4) } else { (turn * 2.0 - 1.0, -0.4) };
        let p = x * (1.0 - x);
        sign * 16.0 * p / (5.0 - 4.0 * p)
    }
}

fn check(what: &str, ok: bool) -> Res {
    if ok {
        return Ok(());
    }
    println!("FALHOU  {what}");
    Err(E_FAIL.into())
}

fn enumerator() -> Res<IMMDeviceEnumerator> {
    // SAFETY: contrato do COM.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }
}

/// O aparelho aparece na lista, com um nome.
fn device() -> Res<IMMDevice> {
    // SAFETY: contrato do COM; o texto devolvido vale até a variante ser liberada.
    unsafe {
        let all = enumerator()?;
        let list = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        check("uma saída na lista", list.GetCount()? == 1)?;
        check("nenhuma entrada", all.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?.GetCount()? == 0)?;
        let device = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let (id, same) = (device.GetId()?, list.Item(0)?.GetId()?);
        check("a mesma saída", id.as_wide() == same.as_wide())?;
        check("a saída pelo nome", all.GetDevice(PCWSTR(id.0)).is_ok())?;
        CoTaskMemFree(Some(id.0.cast()));
        CoTaskMemFree(Some(same.0.cast()));
        check("é saída", device.cast::<IMMEndpoint>()?.GetDataFlow()? == eRender)?;
        let store: IPropertyStore = device.OpenPropertyStore(STGM_READ)?;
        let mut name = store.GetValue(&NAME)?;
        let text = name.Anonymous.Anonymous.Anonymous.pwszVal;
        check("nome da saída", !text.is_null() && !text.as_wide().is_empty())?;
        PropVariantClear(&mut name)?;
        Ok(device)
    }
}

/// Como os jogos e o SDL: o formato do sistema, e um evento a cada período.
fn by_event(device: &IMMDevice, notes: [u32; 2], ms: u32) -> Res {
    // SAFETY: contrato do COM; as áreas têm os tamanhos pedidos.
    unsafe {
        let client: IAudioClient3 = device.Activate(CLSCTX_ALL, None)?;
        check("sem preparar, nada funciona", client.GetBufferSize().is_err())?;
        let format = client.GetMixFormat()?;
        let rate = (*format).nSamplesPerSec;
        check("formato do sistema", (*format).nBlockAlign == 8 && rate == 48_000)?;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 0, 0, format, None)?;
        CoTaskMemFree(Some(format.cast()));
        check("começar sem evento é recusado", client.Start().is_err())?;
        let event = CreateEventW(None, false, false, None)?;
        client.SetEventHandle(event)?;
        let size = client.GetBufferSize()?;
        let render: IAudioRenderClient = client.GetService()?;
        let clock: IAudioClock = client.GetService()?;
        let volume: ISimpleAudioVolume = client.GetService()?;
        volume.SetMasterVolume(1.0, core::ptr::null())?;
        check("mais do que cabe é recusado", render.GetBuffer(size + 1).is_err())?;
        let notes = notes.map(|hz| Note { rate, hz });
        let (mut i, total) = (0, rate / 1000 * ms);
        let mut started = false;
        while i < total {
            let n = (size - client.GetCurrentPadding()?).min(total - i);
            if n > 0 {
                let out = render.GetBuffer(n)?.cast::<[f32; 2]>();
                (0..n).for_each(|k| out.add(k as usize).write([notes[0].at(i + k), notes[1].at(i + k)]));
                render.ReleaseBuffer(n, 0)?;
                i += n;
            }
            if !started {
                client.Start()?;
                started = true;
            }
            check("aviso de lugar livre", WaitForSingleObject(event, 1000) == WAIT_OBJECT_0)?;
        }
        // O que saiu da fila ainda leva um pouco para tocar.
        let (mut position, mut played) = (0, 0);
        for _ in 0..200 {
            clock.GetPosition(&mut position, None)?;
            played = position * 1000 / clock.GetFrequency()?;
            if played >= ms.into() {
                break;
            }
            Sleep(10);
        }
        check(&format!("o relógio conta o que tocou: {played} de {ms} ms"), played == ms.into())?;
        check("a fila acabou", client.GetCurrentPadding()? == 0)?;
        client.Stop()?;
        client.Reset()?;
        clock.GetPosition(&mut position, None)?;
        check("e volta a zero", position == 0)?;
        CloseHandle(event)
    }
}

fn pcm(channels: u16, rate: u32, bits: u16) -> WAVEFORMATEX {
    let frame = channels * bits / 8;
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: channels,
        nSamplesPerSec: rate,
        nAvgBytesPerSec: rate * u32::from(frame),
        nBlockAlign: frame,
        wBitsPerSample: bits,
        cbSize: 0,
    }
}

/// Como programas simples: 44,1 kHz com 16 bits, olhando de tempos em tempos.
fn by_polling(device: &IMMDevice, notes: [u32; 2], ms: u32) -> Res {
    const RATE: u32 = 44_100;
    // SAFETY: contrato do COM; as áreas têm os tamanhos pedidos.
    unsafe {
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = pcm(2, RATE, 16);
        client.IsFormatSupported(AUDCLNT_SHAREMODE_SHARED, &format, None).ok()?;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, &format, None)?;
        let render: IAudioRenderClient = client.GetService()?;
        let size = client.GetBufferSize()?;
        check("100 ms de espaço", size == RATE / 10)?;
        let notes = notes.map(|hz| Note { rate: RATE, hz });
        let (mut i, total) = (0, RATE / 100 * (ms / 10));
        while i < total {
            let n = (size - client.GetCurrentPadding()?).min(total - i);
            let out = render.GetBuffer(n)?.cast::<[i16; 2]>();
            if n > 0 {
                (0..n).for_each(|k| {
                    out.add(k as usize).write([0, 1].map(|c: usize| (notes[c].at(i + k) * 32767.0) as i16))
                });
            }
            render.ReleaseBuffer(n, 0)?;
            if i == 0 {
                client.Start()?;
            }
            i += n;
            Sleep(20);
        }
        while client.GetCurrentPadding()? > 0 {
            Sleep(10);
        }
        client.Stop()
    }
}

static FINISHED: AtomicU32 = AtomicU32::new(0);
extern "system" fn on_wave(_: HWAVEOUT, message: u32, event: usize, _: usize, _: usize) {
    if message == MM_WOM_DONE {
        FINISHED.fetch_add(1, Ordering::Relaxed);
        // SAFETY: o evento vive até o som ser fechado.
        let _ = unsafe { SetEvent(HANDLE(event as *mut _)) };
    }
}

fn wave(what: &str, code: u32) -> Res {
    check(&format!("{what} (erro {code})"), code == 0)
}

/// Como nos programas antigos: 22 kHz, 8 bits, um canal, com dois trechos que se revezam.
fn by_wave(hz: u32, ms: u32) -> Res {
    const RATE: u32 = 22_050;
    const PART: u32 = 2205;
    const HEADER: u32 = size_of::<WAVEHDR>() as u32;
    // SAFETY: contrato da `winmm`; cabeçalhos e dados vivem até o som ser fechado.
    unsafe {
        let event = CreateEventW(None, false, false, None)?;
        let mut h = HWAVEOUT::default();
        let odd = pcm(1, RATE, 12);
        let refused = waveOutOpen(None, WAVE_MAPPER, &odd, None, None, CALLBACK_NULL | WAVE_FORMAT_QUERY);
        check("formato estranho é recusado", refused == WAVERR_BADFORMAT)?;
        let (function, data) = (on_wave as *const () as usize, event.0 as usize);
        let format = pcm(1, RATE, 8);
        wave("abrir", waveOutOpen(Some(&mut h), WAVE_MAPPER, &format, Some(function), Some(data), CALLBACK_FUNCTION))?;
        let mut data = vec![[0u8; PART as usize]; 2];
        let mut headers = [WAVEHDR::default(); 2];
        for (header, data) in headers.iter_mut().zip(&mut data) {
            header.lpData = windows::core::PSTR(data.as_mut_ptr());
            header.dwBufferLength = PART;
            wave("preparar", waveOutPrepareHeader(h, header, HEADER))?;
        }
        let headers = headers.as_mut_ptr();
        let note = Note { rate: RATE, hz };
        let parts = ms / 100;
        FINISHED.store(0, Ordering::Relaxed);
        for i in 0..parts {
            while i >= FINISHED.load(Ordering::Relaxed) + 2 {
                check("aviso de trecho tocado", WaitForSingleObject(event, 2000) == WAIT_OBJECT_0)?;
            }
            let which = (i % 2) as usize;
            for (k, b) in data[which].iter_mut().enumerate() {
                *b = (note.at(i * PART + k as u32) * 127.0 + 128.0) as u8;
            }
            wave("tocar", waveOutWrite(h, headers.add(which), HEADER))?;
        }
        check("fechar tocando é recusado", waveOutClose(h) == WAVERR_STILLPLAYING)?;
        while FINISHED.load(Ordering::Relaxed) < parts {
            check("aviso do fim", WaitForSingleObject(event, 2000) == WAIT_OBJECT_0)?;
        }
        let mut time = MMTIME { wType: TIME_SAMPLES, ..Default::default() };
        wave("posição", waveOutGetPosition(h, &mut time, size_of::<MMTIME>() as u32))?;
        check("tocou tudo", { time.u.sample } == parts * PART)?;
        for i in 0..2 {
            wave("soltar", waveOutUnprepareHeader(h, headers.add(i), HEADER))?;
        }
        wave("fechar", waveOutClose(h))?;
        CloseHandle(event)
    }
}

/// Um arquivo WAV na memória: 11 kHz, 16 bits, um canal.
fn sound_file(hz: u32, ms: u32) -> Vec<u8> {
    const RATE: u32 = 11_025;
    let note = Note { rate: RATE, hz };
    let data: Vec<u8> = (0..RATE * ms / 1000).flat_map(|i| ((note.at(i) * 32767.0) as i16).to_le_bytes()).collect();
    let mut file = b"RIFF".to_vec();
    file.extend((data.len() as u32 + 36).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

fn play_file(path: PCWSTR, flags: SND_FLAGS) -> Res {
    // SAFETY: nome terminado em zero, ou um arquivo inteiro na memória.
    let ok: BOOL = unsafe { PlaySoundW(path, None, flags) };
    check("PlaySound", ok.as_bool())
}

extern "system" fn background(hz: usize) -> u32 {
    by_wave(hz as u32, 600).is_err().into()
}

/// As notas são as que `cargo xtask testar` procura na gravação.
fn test() -> Res {
    let device = device()?;
    by_event(&device, [440, 660], 400)?;
    by_polling(&device, [880, 550], 400)?;
    by_wave(330, 400)?;
    let file = sound_file(1000, 300);
    play_file(PCWSTR(file.as_ptr().cast()), SND_MEMORY | SND_SYNC | SND_NODEFAULT)?;
    // Dois sons ao mesmo tempo.
    // SAFETY: a função existe enquanto o programa rodar.
    let other = unsafe { programas_windows::CreateThread(0, 0, background, 300, 0, core::ptr::null_mut()) };
    by_event(&device, [700, 700], 600)?;
    let mut code = 1;
    // SAFETY: a thread é nossa.
    unsafe {
        programas_windows::WaitForSingleObject(other, 5000);
        programas_windows::GetExitCodeThread(other, &mut code);
    }
    check("os dois juntos", code == 0)
}

/// Sem placa, os programas veem um computador sem som, e não erros estranhos.
fn none() -> Res {
    let all = enumerator()?;
    // SAFETY: contrato do COM e da `winmm`.
    unsafe {
        check("lista vazia", all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?.GetCount()? == 0)?;
        check("sem saída padrão", all.GetDefaultAudioEndpoint(eRender, eConsole).is_err())?;
        check("winmm sem aparelhos", waveOutGetNumDevs() == 0)?;
        let mut h = HWAVEOUT::default();
        let code = waveOutOpen(Some(&mut h), WAVE_MAPPER, &pcm(2, 44_100, 16), None, None, CALLBACK_NULL);
        check("winmm não abre", code == MMSYSERR_NODRIVER)?;
    }
    let file = sound_file(1000, 100);
    check("PlaySound recusa", play_quietly(&file))
}
fn play_quietly(file: &[u8]) -> bool {
    // SAFETY: um arquivo inteiro na memória.
    unsafe { !PlaySoundW(PCWSTR(file.as_ptr().cast()), None, SND_MEMORY | SND_SYNC).as_bool() }
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> ! {
    let argument = String::from_utf16_lossy(arguments());
    let result = match argument.as_str() {
        "teste" => test(),
        "nenhum" => none(),
        "" => {
            println!("Uso: som <arquivo.wav>");
            Ok(())
        }
        path => {
            let path: Vec<u16> = path.trim_matches('"').encode_utf16().chain([0]).collect();
            play_file(PCWSTR(path.as_ptr()), SND_FILENAME | SND_SYNC | SND_NODEFAULT)
        }
    };
    if let Err(e) = &result {
        println!("som: erro {:#x}", e.code().0);
    }
    // SAFETY: encerra o programa.
    unsafe { ExitProcess(result.is_err().into()) }
}
