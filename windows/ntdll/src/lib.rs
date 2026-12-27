//! `ntdll.dll` do Fusao: chamadas ao kernel, ligação de DLLs e memória dinâmica.
//! O comportamento segue a documentação da Microsoft e a do projeto Wine.
#![no_std]
#![allow(non_snake_case)]
// Funções exportadas seguem os contratos publicados do Windows.
#![allow(clippy::missing_safety_doc)]

mod exceptions;
mod heap;
mod loader;
mod threads;
mod unwind;

use apoio::lock::Section;
use apoio::seh::{Context, Record};
use apoio::teb;
use core::arch::naked_asm;
use ntabi::{CURRENT_PROCESS, Call, STDERR, VERSION, status, teb as teb_at};

apoio::no_cxx!();

macro_rules! calls {
    ($($name:ident = $call:ident ( $($arg:ident : $t:ty),* );)*) => {$(
        #[unsafe(naked)]
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($arg: $t),*) -> u32 {
            naked_asm!("mov r10, rcx", "mov eax, {n}", "syscall", "ret", n = const Call::$call as u32)
        }
    )*};
}

calls! {
    NtTerminateProcess = TerminateProcess(process: u64, status: u32);
    NtWriteFile = WriteFile(file: u64, event: u64, apc: u64, context: u64, iosb: *mut [u64; 2],
        buffer: *const u8, len: u32, offset: *const i64, key: *const u32);
    NtReadFile = ReadFile(file: u64, event: u64, apc: u64, context: u64, iosb: *mut [u64; 2],
        buffer: *mut u8, len: u32, offset: *const i64, key: *const u32);
    NtAllocateVirtualMemory = AllocateVirtualMemory(process: u64, base: *mut usize, zero_bits: usize,
        size: *mut usize, kind: u32, protect: u32);
    NtFreeVirtualMemory = FreeVirtualMemory(process: u64, base: *mut usize, size: *mut usize, kind: u32);
    NtProtectVirtualMemory = ProtectVirtualMemory(process: u64, base: *mut usize, size: *mut usize,
        protect: u32, old: *mut u32);
    NtQueryVirtualMemory = QueryVirtualMemory(process: u64, addr: usize, class: u32, out: *mut u8,
        len: usize, returned: *mut usize);
    NtDelayExecution = DelayExecution(alertable: u8, interval: *const i64);
    NtYieldExecution = YieldExecution();
    NtQuerySystemTime = QuerySystemTime(out: *mut u64);
    NtQueryPerformanceCounter = QueryPerformanceCounter(counter: *mut u64, frequency: *mut u64);
    NtClose = Close(h: u64);
    NtCreateFile = CreateFile(out: *mut u64, access: u32, object: *const [usize; 6], iosb: *mut [u64; 2], size: *const u64, attributes: u32, share: u32, disposition: u32, options: u32, ea: usize, ea_len: u32);
    NtOpenFile = OpenFile(out: *mut u64, access: u32, object: *const [usize; 6], iosb: *mut [u64; 2], share: u32, options: u32);
    NtQueryInformationFile = QueryInformationFile(h: u64, iosb: *mut [u64; 2], out: *mut u8, len: u32, class: u32);
    NtSetInformationFile = SetInformationFile(h: u64, iosb: *mut [u64; 2], data: *const u8, len: u32, class: u32);
    NtQueryDirectoryFile = QueryDirectoryFile(h: u64, event: u64, apc: u64, context: u64, iosb: *mut [u64; 2], out: *mut u8, len: u32, class: u32, single: u8, pattern: *const [usize; 2], restart: u8);
    NtQueryFullAttributesFile = QueryFullAttributesFile(object: *const [usize; 6], out: *mut u8);
    NtQueryVolumeInformationFile = QueryVolumeInformationFile(h: u64, iosb: *mut [u64; 2], out: *mut u8, len: u32, class: u32);
    NtFlushBuffersFile = FlushBuffersFile(h: u64, iosb: *mut [u64; 2]);
    NtDuplicateObject = DuplicateObject(source_process: u64, source: u64, target_process: u64, target: *mut u64, access: u32, attributes: u32, options: u32);
    NtCreateThreadEx = CreateThread(out: *mut u64, access: u32, object: usize, process: u64, start: usize,
        argument: usize, flags: u32, zero_bits: usize, stack: usize, max_stack: usize, attributes: usize);
    NtTerminateThread = TerminateThread(thread: u64, status: u32);
    NtResumeThread = ResumeThread(thread: u64, count: *mut u32);
    NtQueryInformationThread = QueryInformationThread(thread: u64, class: u32, out: *mut u8, len: u32, returned: *mut u32);
    NtWaitForSingleObject = WaitForSingleObject(h: u64, alertable: u8, deadline: *const i64);
    NtWaitForMultipleObjects = WaitForMultipleObjects(count: u32, handles: *const u64, any: u32, alertable: u8,
        deadline: *const i64);
    NtCreateEvent = CreateEvent(out: *mut u64, access: u32, object: usize, kind: u32, set: u8);
    NtSetEvent = SetEvent(h: u64, old: *mut i32);
    NtResetEvent = ResetEvent(h: u64, old: *mut i32);
    NtCreateMutant = CreateMutant(out: *mut u64, access: u32, object: usize, owned: u8);
    NtReleaseMutant = ReleaseMutant(h: u64, old: *mut i32);
    NtCreateSemaphore = CreateSemaphore(out: *mut u64, access: u32, object: usize, count: i32, max: i32);
    NtReleaseSemaphore = ReleaseSemaphore(h: u64, count: i32, old: *mut i32);
    NtContinue = Continue(context: *mut Context, alertable: u8);
    NtRaiseException = RaiseException(record: *mut Record, context: *mut Context, first: u8);
    FusaoSetDispatcher = SetDispatcher(function: usize);
    FusaoMapImage = MapImage(name: *const u8, len: usize, base: *mut usize);
    FusaoRandom = Random(buffer: *mut u8, len: usize);
    FusaoConsoleSize = ConsoleSize(out: *mut u32);
}

fn peb() -> *mut u8 {
    teb(teb_at::PEB) as *mut u8
}

/// Mensagem do sistema para o usuário, pela saída de erro.
fn message(parts: &[&[u8]]) {
    for p in parts {
        let mut iosb = [0; 2];
        let nul = core::ptr::null();
        // SAFETY: ponteiros válidos durante a chamada.
        unsafe { NtWriteFile(STDERR, 0, 0, 0, &mut iosb, p.as_ptr(), p.len() as u32, nul, nul.cast()) };
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlExitUserProcess(code: u32) -> ! {
    loader::shutdown();
    // SAFETY: encerra o próprio processo.
    unsafe { NtTerminateProcess(CURRENT_PROCESS, code) };
    apoio::fail_fast()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlNtStatusToDosError(s: u32) -> u32 {
    match s {
        status::SUCCESS => 0,
        status::ACCESS_VIOLATION => 998,
        status::OBJECT_TYPE_MISMATCH => 6,
        status::MUTANT_NOT_OWNED => 288,
        status::SEMAPHORE_LIMIT_EXCEEDED => 298,
        status::TIMEOUT => 1460,
        status::INVALID_HANDLE => 6,
        status::INVALID_PARAMETER => 87,
        status::NO_MEMORY => 8,
        status::CONFLICTING_ADDRESSES => 487,
        status::ACCESS_DENIED => 5,
        status::OBJECT_NAME_NOT_FOUND => 2,
        status::INVALID_IMAGE_FORMAT => 193,
        status::DLL_NOT_FOUND => 126,
        status::ENTRYPOINT_NOT_FOUND => 127,
        status::NOT_SUPPORTED => 50,
        status::NOT_IMPLEMENTED => 1,
        status::OBJECT_PATH_NOT_FOUND => 3,
        status::NO_SUCH_FILE | status::NO_SUCH_DEVICE => 2,
        status::OBJECT_NAME_COLLISION => 183,
        status::OBJECT_NAME_INVALID => 123,
        status::SHARING_VIOLATION => 32,
        status::NOT_A_DIRECTORY => 267,
        status::FILE_IS_A_DIRECTORY => 5,
        status::DIRECTORY_NOT_EMPTY => 145,
        status::DISK_FULL => 112,
        status::END_OF_FILE => 38,
        status::NO_MORE_FILES => 18,
        status::TOO_MANY_OPENED_FILES => 4,
        status::BUFFER_OVERFLOW => 234,
        status::INFO_LENGTH_MISMATCH => 24,
        status::INVALID_INFO_CLASS => 87,
        status::INVALID_DEVICE_REQUEST => 1,
        status::FILE_TOO_LARGE => 223,
        status::IO_DEVICE_ERROR => 1117,
        status::DISK_CORRUPT_ERROR => 1393,
        _ => 317,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlInitializeCriticalSection(cs: *mut Section) -> u32 {
    // SAFETY: contrato da função.
    unsafe { cs.write(Section::new()) };
    status::SUCCESS
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlEnterCriticalSection(cs: *const Section) -> u32 {
    // SAFETY: idem.
    unsafe { (*cs).acquire() };
    status::SUCCESS
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlTryEnterCriticalSection(cs: *const Section) -> u8 {
    // SAFETY: idem.
    unsafe { (*cs).try_acquire().into() }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlLeaveCriticalSection(cs: *const Section) -> u32 {
    // SAFETY: idem.
    unsafe { (*cs).release() };
    status::SUCCESS
}

/// `info` aponta para RTL_OSVERSIONINFOW.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlGetVersion(info: *mut u32) -> u32 {
    let (major, minor, build) = VERSION;
    for (i, v) in [major, minor, build.into(), 2].into_iter().enumerate() {
        // SAFETY: contrato da função.
        unsafe { info.add(1 + i).write(v) };
    }
    status::SUCCESS
}

/// Só a informação básica: código de saída, PEB, processadores, prioridade e número.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn NtQueryInformationProcess(
    process: u64,
    class: u32,
    out: *mut u64,
    len: u32,
    done: *mut u32,
) -> u32 {
    if class != 0 {
        return status::INVALID_INFO_CLASS;
    }
    if process != u64::MAX {
        return status::INVALID_HANDLE;
    }
    if len != 48 {
        return status::INFO_LENGTH_MISMATCH;
    }
    // SAFETY: contrato da função: 48 bytes.
    unsafe {
        let info = [0x103, teb(teb_at::PEB) as u64, 1, 8, teb(teb_at::PROCESS_ID) as u64, 0];
        out.cast::<[u64; 6]>().write_unaligned(info);
        if !done.is_null() {
            done.write(len);
        }
    }
    status::SUCCESS
}
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemInformation(_class: u32, _out: usize, _len: u32, _done: usize) -> u32 {
    status::NOT_IMPLEMENTED
}
/// Nenhum dispositivo do Fusao aceita comandos próprios.
#[unsafe(no_mangle)]
pub extern "system" fn NtDeviceIoControlFile(
    _file: u64,
    _event: u64,
    _routine: usize,
    _context: usize,
    _block: usize,
    _code: u32,
    _input: usize,
    _input_len: u32,
    _output: usize,
    _output_len: u32,
) -> u32 {
    status::INVALID_DEVICE_REQUEST
}
