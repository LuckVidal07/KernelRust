//! As chaves que existem antes de qualquer programa gravar algo: as que programas comuns
//! consultam sem que um instalador as tenha criado.

use crate::{Change, DWORD, EXPAND_SZ, Key, SZ, USER, apply, split, text, text_data};
use alloc::format;
use alloc::string::ToString;

/// Versão do Windows que o sistema declara.
const VERSION: (u32, u32, u16) = ntabi::VERSION;

const SOFTWARE: &[(&str, &[(&str, &str)])] = &[
    (
        r"Microsoft\Windows\CurrentVersion",
        &[
            ("ProgramFilesDir", r"C:\Program Files"),
            ("CommonFilesDir", r"C:\Program Files\Common Files"),
            ("ProgramW6432Dir", r"C:\Program Files"),
            ("DevicePath", r"C:\Windows\inf"),
        ],
    ),
    (r"Microsoft\Windows\CurrentVersion\App Paths", &[]),
    (r"Microsoft\Windows\CurrentVersion\Run", &[]),
    (r"Microsoft\Windows\CurrentVersion\Uninstall", &[]),
    (r"Microsoft\Windows\CurrentVersion\Policies", &[]),
    (r"Classes", &[]),
    (r"Classes\CLSID", &[]),
    (r"Classes\Interface", &[]),
    (r"Classes\.txt", &[("", "txtfile"), ("Content Type", "text/plain"), ("PerceivedType", "text")]),
    (r"Classes\txtfile", &[("", "Documento de texto")]),
    (r"Policies", &[]),
];

/// `Control Panel\International`: o formato brasileiro.
const INTERNATIONAL: &[(&str, &str)] = &[
    ("Locale", "00000416"),
    ("LocaleName", "pt-BR"),
    ("sLanguage", "PTB"),
    ("sCountry", "Brasil"),
    ("iCountry", "55"),
    ("sShortDate", "dd/MM/yyyy"),
    ("sLongDate", "dddd, d' de 'MMMM' de 'yyyy"),
    ("sYearMonth", "MMMM' de 'yyyy"),
    ("sDate", "/"),
    ("iDate", "1"),
    ("sTimeFormat", "HH:mm:ss"),
    ("sShortTime", "HH:mm"),
    ("sTime", ":"),
    ("iTime", "1"),
    ("iTLZero", "1"),
    ("s1159", ""),
    ("s2359", ""),
    ("sDecimal", ","),
    ("sThousand", "."),
    ("sGrouping", "3;0"),
    ("iDigits", "2"),
    ("iLZero", "1"),
    ("iNegNumber", "1"),
    ("sNativeDigits", "0123456789"),
    ("sNegativeSign", "-"),
    ("sPositiveSign", ""),
    ("sCurrency", "R$"),
    ("sMonDecimalSep", ","),
    ("sMonThousandSep", "."),
    ("sMonGrouping", "3;0"),
    ("iCurrDigits", "2"),
    ("iCurrency", "2"),
    ("iNegCurr", "9"),
    ("sList", ";"),
    ("iMeasure", "0"),
    ("iPaperSize", "9"),
    ("iFirstDayOfWeek", "6"),
    ("iFirstWeekOfYear", "0"),
    ("iCalendarType", "1"),
];

const DESKTOP: &[(&str, &str)] = &[
    ("DragFullWindows", "1"),
    ("FontSmoothing", "2"),
    ("CursorBlinkRate", "530"),
    ("MenuShowDelay", "400"),
    ("WheelScrollLines", "3"),
    ("WheelScrollChars", "3"),
    ("Wallpaper", ""),
];

const FOLDERS: &[(&str, &str)] = &[
    ("AppData", r"AppData\Roaming"),
    ("Local AppData", r"AppData\Local"),
    ("Desktop", "Desktop"),
    ("Personal", "Documents"),
    ("My Pictures", "Pictures"),
    ("My Music", "Music"),
    ("My Video", "Videos"),
];

/// A árvore inicial.
pub fn base() -> Key {
    let mut root = Key::default();
    let mut set = |path: &str, name: &str, kind: u32, data: &[u8]| {
        apply(&mut root, &split(&text(path)), 0, Change::Set { name: &text(name), kind, data });
    };
    let user = format!(r"User\{USER}");

    let (major, minor, build) = VERSION;
    let current = r"Machine\Software\Microsoft\Windows NT\CurrentVersion";
    for (name, value) in [
        ("ProductName", "Windows 10 Pro"),
        ("EditionID", "Professional"),
        ("InstallationType", "Client"),
        ("CurrentVersion", "6.3"),
        ("CurrentBuild", &build.to_string()),
        ("CurrentBuildNumber", &build.to_string()),
        ("DisplayVersion", "22H2"),
        ("ReleaseId", "2009"),
        ("SystemRoot", r"C:\Windows"),
    ] {
        set(current, name, SZ, &text_data(value));
    }
    for (name, value) in [("CurrentMajorVersionNumber", major), ("CurrentMinorVersionNumber", minor), ("UBR", 0)] {
        set(current, name, DWORD, &value.to_le_bytes());
    }
    let control = r"Machine\System\CurrentControlSet\Control";
    set(&format!(r"{control}\Nls\Language"), "Default", SZ, &text_data("0416"));
    set(&format!(r"{control}\Nls\Language"), "InstallLanguage", SZ, &text_data("0416"));
    for (name, value) in [("ACP", "65001"), ("OEMCP", "65001")] {
        set(&format!(r"{control}\Nls\CodePage"), name, SZ, &text_data(value));
    }
    set(&format!(r"{control}\FileSystem"), "LongPathsEnabled", DWORD, &1u32.to_le_bytes());
    let environment = format!(r"{control}\Session Manager\Environment");
    for (name, value) in [("OS", "Windows_NT"), ("PROCESSOR_ARCHITECTURE", "AMD64")] {
        set(&environment, name, SZ, &text_data(value));
    }
    set(&environment, "windir", EXPAND_SZ, &text_data("%SystemRoot%"));

    for (name, value) in INTERNATIONAL {
        set(&format!(r"{user}\Control Panel\International"), name, SZ, &text_data(value));
    }
    for (name, value) in DESKTOP {
        set(&format!(r"{user}\Control Panel\Desktop"), name, SZ, &text_data(value));
    }
    let explorer = format!(r"{user}\Software\Microsoft\Windows\CurrentVersion\Explorer");
    for (name, folder) in FOLDERS {
        set(&format!(r"{explorer}\Shell Folders"), name, SZ, &text_data(&format!(r"C:\Users\usuario\{folder}")));
        let expand = text_data(&format!(r"%USERPROFILE%\{folder}"));
        set(&format!(r"{explorer}\User Shell Folders"), name, EXPAND_SZ, &expand);
    }

    // O DirectX é o do Wine, e só há driver de Vulkan.
    set(&format!(r"{user}\Software\Wine\Direct3D"), "renderer", SZ, &text_data("vulkan"));

    let mut create = |path: &str| apply(&mut root, &split(&text(path)), 0, Change::Create);
    create(r"Machine\Hardware");
    create(&format!(r"{user}\Software\Classes\Local Settings"));
    create(&format!(r"{user}\Environment"));
    create(r"Machine\System\CurrentControlSet\Services");
    create(r"Machine\System\CurrentControlSet\Hardware Profiles\Current");
    for (path, values) in SOFTWARE {
        let path = format!(r"Machine\Software\{path}");
        apply(&mut root, &split(&text(&path)), 0, Change::Create);
        for (name, value) in *values {
            let data = text_data(value);
            apply(&mut root, &split(&text(&path)), 0, Change::Set { name: &text(name), kind: SZ, data: &data });
        }
    }
    root
}
