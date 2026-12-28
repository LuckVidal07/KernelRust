//! `ntdll.dll` do Fusao: chamadas ao kernel, ligação de DLLs e memória dinâmica.
//! O comportamento segue a documentação da Microsoft e a do projeto Wine.
#![no_std]
#![allow(non_snake_case)]
// Funções exportadas seguem os contratos publicados do Windows.
#![allow(clippy::missing_safety_doc)]

mod exceptions;
mod heap;
mod loader;
mod text;
mod threads;
mod unwind;

use apoio::lock::Section;
use apoio::seh::{Context, Record};
use apoio::teb;
use core::arch::naked_asm;
use ntabi::{CURRENT_PROCESS, Call, NewProcess, VERSION, params, peb, status, teb as teb_at};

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
    FusaoRam = Ram(out: *mut [u64; 2]);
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
    NtCreateIoCompletion = CreatePort(out: *mut u64, access: u32, object: usize, threads: u32);
    NtSetIoCompletion = PostPort(port: u64, key: usize, context: usize, status: u32, bytes: usize);
    NtRemoveIoCompletionEx = RemovePort(port: u64, out: *mut [usize; 4], cap: u32, count: *mut u32,
        deadline: *const i64, alertable: u8);
    NtFsControlFile = PipeControl(file: u64, event: u64, routine: usize, context: usize, iosb: *mut [u64; 2],
        code: u32, input: usize, input_len: u32, output: *mut u8, output_len: u32);
    NtDeviceIoControlFile = Network(file: u64, event: u64, routine: usize, context: usize, iosb: *mut [u64; 2],
        code: u32, input: usize, input_len: u32, output: usize, output_len: u32);
    FusaoOpenSocket = OpenSocket(out: *mut u64, flags: u32);
    NtTerminateJobObject = TerminateJob(job: u64, code: u32);
    FusaoCreateProcess = CreateProcess(out: *mut [u64; 3], new: *const NewProcess);
    FusaoOpenProcess = OpenProcess(out: *mut u64, id: u32, inherit: u32);
    FusaoQueryProcess = QueryProcess(process: u64, out: *mut [u32; 3]);
    FusaoOpenNamed = OpenNamed(out: *mut u64, object: *const [usize; 6], kind: u32);
    FusaoHandleFlags = HandleFlags(h: u64, mask: u32, values: u32, old: *mut u32);
    FusaoCreatePipe = CreatePipe(read: *mut u64, write: *mut u64, inherit: u32);
    FusaoCreateNamedPipe = CreateNamedPipe(out: *mut u64, object: *const [usize; 6], open_mode: u32,
        pipe_mode: u32, max: u32);
    FusaoWaitPipe = WaitPipe(object: *const [usize; 6], deadline: *const i64);
    FusaoCancelIo = CancelIo(h: u64, iosb: usize, own: u32);
    FusaoBarrier = Barrier();
    FusaoAffinity = Affinity(thread: u64, mask: u64, out: *mut [u64; 3]);
    FusaoWaitIo = WaitIo(iosb: usize, deadline: *const i64);
    FusaoCreateJob = CreateJob(out: *mut u64, object: *const [usize; 6]);
    FusaoAssignJob = AssignJob(job: u64, process: u64, query: u32);
    FusaoSetJob = SetJob(job: u64, class: u32, data: *const u8, len: u32);
    FusaoQueryJob = QueryJob(job: u64, class: u32, out: *mut u8, len: u32, done: *mut u32);
    FusaoQueueApc = QueueApc(thread: u64, routine: usize, context: usize);
    FusaoNextApc = NextApc(out: *mut [usize; 3]);
    FusaoConsoleMode = ConsoleMode(mode: u32);
    NtCreateSection = CreateSection(out: *mut u64, access: u32, object: usize, size: *const u64, protect: u32,
        options: u32, file: u64);
    NtMapViewOfSection = MapView(section: u64, process: u64, base: *mut usize, zero_bits: usize, commit: usize,
        offset: *const i64, len: *mut usize, inherit: u32, options: u32, protect: u32);
    NtUnmapViewOfSection = UnmapView(process: u64, base: usize);
    NtFlushVirtualMemory = FlushView(process: u64, base: *mut usize, len: *mut usize, iosb: *mut [u64; 2]);
    FusaoCreateTimer = CreateTimer(out: *mut u64, kind: u32, object: *const [usize; 6]);
    FusaoSetTimer = SetTimer(timer: u64, due: *const i64, period: u32, old: *mut u32);
    FusaoSetDispatcher = SetDispatcher(function: usize);
    FusaoMapImage = MapImage(name: *const u8, len: usize, base: *mut usize);
    FusaoRandom = Random(buffer: *mut u8, len: usize);
    FusaoSound = Sound(op: u32, a: u64, b: u64, c: u64);
    FusaoConsoleSize = ConsoleSize(out: *mut u32);
}

fn peb() -> *mut u8 {
    teb(teb_at::PEB) as *mut u8
}

/// Mensagem do sistema para o usuário, pela saída de erro.
fn message(parts: &[&[u8]]) {
    // SAFETY: o kernel preencheu PEB e parâmetros antes de o processo começar.
    let output = unsafe {
        let parameters = peb().add(peb::PARAMETERS).cast::<*const u8>().read();
        parameters.add(params::STDERR).cast::<u64>().read()
    };
    for p in parts {
        let mut iosb = [0; 2];
        let nul = core::ptr::null();
        // SAFETY: ponteiros válidos durante a chamada.
        unsafe { NtWriteFile(output, 0, 0, 0, &mut iosb, p.as_ptr(), p.len() as u32, nul, nul.cast()) };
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
        status::ACCESS_DENIED | status::INVALID_VIEW_SIZE => 5,
        status::NOT_MAPPED_VIEW => 487,
        status::INVALID_FILE_FOR_SECTION => 193,
        status::SECTION_TOO_BIG => 8,
        status::MAPPED_FILE_SIZE_ZERO => 1006,
        status::MAPPED_ALIGNMENT => 1132,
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
        status::PIPE_BROKEN => 109,
        status::IO_TIMEOUT => 121,
        status::INVALID_PIPE_STATE => 230,
        status::INSTANCE_NOT_AVAILABLE | status::PIPE_NOT_AVAILABLE | status::PIPE_BUSY => 231,
        status::PIPE_CLOSING | status::PIPE_EMPTY => 232,
        status::PIPE_DISCONNECTED => 233,
        status::PIPE_CONNECTED => 535,
        status::PIPE_LISTENING => 536,
        status::ABANDONED => 735,
        status::CANCELLED => 995,
        status::PENDING => 997,
        status::OBJECT_NAME_EXISTS => 183,
        status::PROCESS_IS_TERMINATING => 5,
        _ => ntabi::net::ERRORS.iter().find(|e| e.0 == s).map_or(317, |e| e.2),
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

/// Compara a versão com a pedida, campo por campo, como diz `mask`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn RtlVerifyVersionInfo(info: *const u32, fields: u32, mask: u64) -> u32 {
    const MISMATCH: u32 = 0xc000_0059;
    // SAFETY: contrato da função.
    let wanted = |i: usize| unsafe { info.add(i).read() };
    // Campo, valor pedido e valor real. Versão maior, menor e pacote de serviço (zero)
    // formam um só número, comparado do mais ao menos importante.
    let ordered = [(2, wanted(1), VERSION.0), (1, wanted(2), VERSION.1), (0x20, 0, 0), (0x10, 0, 0)];
    let single = [(4, wanted(3), u32::from(VERSION.2)), (8, wanted(4), 2)];
    let holds = |field: u32, order: core::cmp::Ordering| match mask >> (field.trailing_zeros() * 3) & 7 {
        1 => order.is_eq(),
        2 => order.is_gt(),
        3 => order.is_ge(),
        4 => order.is_lt(),
        5 => order.is_le(),
        _ => true,
    };
    let chosen = || ordered.iter().filter(|f| fields & f.0 != 0);
    let version = chosen().map(|f| f.2.cmp(&f.1)).find(|o| o.is_ne()).unwrap_or(core::cmp::Ordering::Equal);
    let ok = chosen().next().is_none_or(|f| holds(f.0, version))
        && single.iter().filter(|f| fields & f.0 != 0).all(|f| holds(f.0, f.2.cmp(&f.1)));
    if ok { status::SUCCESS } else { MISMATCH }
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
    if len != 48 {
        return status::INFO_LENGTH_MISMATCH;
    }
    let mut about = [0; 3];
    // SAFETY: contrato da função: 48 bytes.
    unsafe {
        match FusaoQueryProcess(process, &mut about) {
            0 => {}
            s => return s,
        }
        let [exit, id, parent] = about.map(u64::from);
        // O PEB de outro processo não pode ser lido daqui.
        let peb = if id == teb(teb_at::PROCESS_ID) as u64 { teb(teb_at::PEB) as u64 } else { 0 };
        let mut cores = [0; 3];
        if peb != 0 {
            FusaoAffinity(0, 0, &mut cores);
        }
        let info = [exit, peb, cores[0], 8, id, parent];
        out.cast::<[u64; 6]>().write_unaligned(info);
        if !done.is_null() {
            done.write(len);
        }
    }
    status::SUCCESS
}
/// Cancela a operação do bloco `which`, ou todas as do handle se for nulo.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn NtCancelIoFileEx(h: u64, which: usize, iosb: *mut [u64; 2]) -> u32 {
    // SAFETY: o endereço só é comparado; `iosb` é contrato da função.
    unsafe { cancelled(FusaoCancelIo(h, which, 0), iosb) }
}
/// Cancela as operações desta thread no handle.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn NtCancelIoFile(h: u64, iosb: *mut [u64; 2]) -> u32 {
    // SAFETY: idem.
    unsafe { cancelled(FusaoCancelIo(h, 0, 1), iosb) }
}
unsafe fn cancelled(s: u32, iosb: *mut [u64; 2]) -> u32 {
    let s = if s == status::OBJECT_NAME_NOT_FOUND { status::NOT_FOUND } else { s };
    // SAFETY: contrato de quem chama.
    unsafe { iosb.write([s.into(), 0]) };
    s
}
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemInformation(_class: u32, _out: usize, _len: u32, _done: usize) -> u32 {
    status::NOT_IMPLEMENTED
}
/// Cano com nome, ou sem nome quando o objeto é relativo à pasta dos canos.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn NtCreateNamedPipeFile(
    out: *mut u64,
    _access: u32,
    object: *const [usize; 6],
    iosb: *mut [u64; 2],
    share: u32,
    disposition: u32,
    options: u32,
    messages: u32,
    read_messages: u32,
    no_wait: u32,
    max: u32,
    _in_quota: u32,
    _out_quota: u32,
    _timeout: *const i64,
) -> u32 {
    const CREATE: u32 = 2;
    const SYNCHRONOUS: u32 = 0x30;
    // Quem pode escrever do outro lado é o cliente: isso é a entrada do servidor.
    let mut mode = share >> 1 & 1 | (share & 1) << 1;
    if disposition == CREATE {
        mode |= 0x8_0000; // FILE_FLAG_FIRST_PIPE_INSTANCE
    }
    if options & SYNCHRONOUS == 0 {
        mode |= 0x4000_0000; // FILE_FLAG_OVERLAPPED
    }
    let kind = (messages & 1) << 2 | (read_messages & 1) << 1 | no_wait & 1;
    // SAFETY: contrato da função; o kernel confere os endereços.
    unsafe {
        let s = FusaoCreateNamedPipe(out, object, mode, kind, max.min(255));
        if s == 0 {
            iosb.write([0, CREATE.into()]);
        }
        s
    }
}
