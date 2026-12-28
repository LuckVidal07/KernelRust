//! Bibliotecas dos programas Linux dinâmicos, a glibc e as mais usadas, o interpretador de
//! roteiros que muitos chamam por `/bin/sh`, as fontes e, do Wine, as bibliotecas de controles,
//! de DirectX 12 e de C++. São tirados sem alteração dos pacotes do
//! Ubuntu 26.04. Não ficam no repositório: são baixados uma vez, conferidos e guardados em
//! `target`. O disco leva a licença de cada um e `docs/terceiros.md`, que diz onde está o
//! código-fonte. Ao trocar uma versão aqui, atualize também aquele texto.

use crate::Res;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::Command;

const SERVER: &str = "https://archive.ubuntu.com/ubuntu/pool/main";
const CACHE: &str = "target/bibliotecas";
const LOADER: &str = "ld-linux-x86-64.so.2";
/// Cópia já extraída, para o compilador ligar os programas de teste.
pub const EXTRACTED: &str = "target/bibliotecas/lib";
/// Textos em UTF-8, sem nenhum idioma: é o que `LANG` pede.
const LOCALE: &str = "usr/lib/locale/C.utf8/";
const SHELL: &str = "usr/bin/dash";
/// Pasta das bibliotecas no pacote. No disco, elas ficam onde o `ld.so` do Ubuntu procura.
const SOURCE: &str = "usr/lib/x86_64-linux-gnu";
const TARGET: &str = "/lib/x86_64-linux-gnu";
/// As fontes, que os programas de Windows procuram na pasta deles.
const FONTS: &str = "usr/share/fonts/truetype/liberation/";
const FONTS_TARGET: &str = "/windows/fonts";

/// Autoridades que assinam os certificados da internet, um arquivo cada. No disco vão juntas,
/// onde os programas do Ubuntu e a biblioteca OpenSSL as procuram.
const AUTHORITIES: &str = "usr/share/ca-certificates/mozilla/";
const TOGETHER: [&str; 2] = ["/etc/ssl/certs/ca-certificates.crt", "/usr/lib/ssl/cert.pem"];

/// Caminho no servidor e SHA-256, como estão na lista de pacotes da versão.
const PACKAGES: [(&str, &str); 10] = [
    (
        "c/ca-certificates/ca-certificates_20260223_all.deb",
        "f7025ab9b24cd73215510931037b02d6960d89584d0d00afba81851abdbe6ef1",
    ),
    (
        "f/fonts-liberation/fonts-liberation_2.1.5-3build1_all.deb",
        "47f156bc945cfc69cf2f2a0c19b8c82b67a685738d3846673462de6a73266e1b",
    ),
    (
        "g/gcc-16/libatomic1_16-20260322-1ubuntu1_amd64.deb",
        "82fa61135e7154d7958feaa91ec1808a688eb1e0e06822ab35e99e2480feb148",
    ),
    ("g/glibc/libc-bin_2.43-2ubuntu2_amd64.deb", "c34230e6892fa95e498e51640f7131946120b83eb672f586e341fa53bf504359"),
    ("d/dash/dash_0.5.12-12ubuntu3_amd64.deb", "563091a9b615a5a59951c2cc4478163d099df366a051113e8ce5bb2baab7f0c8"),
    ("g/glibc/libc6_2.43-2ubuntu2_amd64.deb", "c13775dc0c984403f3fcad229d14507a9f387763bd07ace1e5f93897ee6b8434"),
    (
        "g/gcc-16/libgcc-s1_16-20260322-1ubuntu1_amd64.deb",
        "2fb4d81c14fdf34251639ae82f5181f9f98480ea16125d535571ac1be9db3065",
    ),
    (
        "g/gcc-16/libstdc++6_16-20260322-1ubuntu1_amd64.deb",
        "a32b9ad585e39bdc7bd15d1eae6293461e6d466859a1dd2f7862d1e40f89b9d8",
    ),
    (
        "n/ncurses/libtinfo6_6.6+20251231-1_amd64.deb",
        "42705a701a98d84c203c6f96f08c6fd6a29a1ef978683e1ffbf0e27535b20ddb",
    ),
    (
        "z/zlib/zlib1g_1.3.dfsg+really1.3.1-1ubuntu3_amd64.deb",
        "c45bbbf9c87457d90b8ba38720c5f01b9388c380d40f303c26f5c4953932da26",
    ),
];

/// As bibliotecas do Wine para programas de Windows: controles (barras de ferramentas, abas,
/// árvores), DirectX 12, DirectSound, XAudio2 e a biblioteca padrão de C++. O pacote tem o Wine
/// inteiro: só os arquivos da lista são guardados.
const WINE: (&str, &str) = (
    "../universe/w/wine/libwine_10.0~repack-12ubuntu1_amd64.deb",
    "5fa58f821aac76ecb538051c98e67adbdf05e570d8a0985e79803592b8c720de",
);
/// Caminho no pacote, caminho no disco e SHA-256.
const FROM_WINE: [(&str, &str, &str); 19] = [
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/d3d12.dll",
        "/windows/system32/d3d12.dll",
        "2e8252be4a285eb4c2a642a5882e836ad3212adca6ea64d41f8b15490a7b163e",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/d3d12core.dll",
        "/windows/system32/d3d12core.dll",
        "15af394674762ae6541c1f1ee600a447dd64e61213e3bc18280a12e9f6694044",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/d3dcompiler_47.dll",
        "/windows/system32/d3dcompiler_47.dll",
        "0cab780991c10376084ecfee3eb8e2cee38e0d7433957601d99eb2d1a6b1660f",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/comctl32.dll",
        "/windows/system32/comctl32.dll",
        "9268f0407cf2c5564c7968fffbb0ce40c7115416f8918efda2065e7499bad0b1",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/msvcp140.dll",
        "/windows/system32/msvcp140.dll",
        "ad6a301ba94e7180c6302a2a77b6702ef421402cb4e52478a8d3639672c0732a",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/msvcp140_1.dll",
        "/windows/system32/msvcp140_1.dll",
        "8d5fb1640620fbe15e8e0a6de111bb736172e6a0c642becd210966555512f43c",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/msvcp140_2.dll",
        "/windows/system32/msvcp140_2.dll",
        "bbcd40d0cc49f713a2bcfddd6239fb9c8068ac912147020895c20b0c197d5f78",
    ),
    (
        "usr/share/doc/libwine/copyright",
        "/usr/share/doc/libwine/copyright",
        "77af9cbd93466bb69bf0db844a94f65c2c9beda78009905dc617eade1a951ba2",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/notepad.exe",
        "/windows/system32/notepad.exe",
        "d81cfbe2a9c1e1e54a72ca69f2fc8000612a14e8da186fa347ededdc6a0b5f0f",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/winemine.exe",
        "/windows/system32/winemine.exe",
        "fb9d5ab8d10633726094c657e1d030b8aa8b2c0f6ddd7fd711615dc849f0b813",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/clock.exe",
        "/windows/system32/clock.exe",
        "2da3e738544a23efc06f761ad0e70e237972dc8a9e8074a5472c8a1eeb1e4011",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/dsound.dll",
        "/windows/system32/dsound.dll",
        "cdd9ac0086292148b43f87434e1aa38ef2ad0d094f3b600cb636129fb2c88173",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/xaudio2_7.dll",
        "/windows/system32/xaudio2_7.dll",
        "e6af6eeb0668730da1a6846a121954ad61a8e85afa3cea803a8fac27267c840f",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/xaudio2_8.dll",
        "/windows/system32/xaudio2_8.dll",
        "fa80b095d2a574d7b6604912231134e68cdc690cab9a406bb6282d22589e30ed",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/xaudio2_9.dll",
        "/windows/system32/xaudio2_9.dll",
        "5ad0c6a1c3f8840a504f5e1eca773713fd4db3adecef5d3c21320fce09f39b07",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/x3daudio1_7.dll",
        "/windows/system32/x3daudio1_7.dll",
        "3ff694afbd4548ec9cc7d6f929e21d7594539c6d662fc81508ec2ad4e44fd49d",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/mfplat.dll",
        "/windows/system32/mfplat.dll",
        "13e3fafdfcb150e9faac04c0e209aca443ac61998e657a0997a6ffa38184970b",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/mfreadwrite.dll",
        "/windows/system32/mfreadwrite.dll",
        "fba043b4188a68864571b6155e8c5045fa7b3f413ed25dfd99d56e5cdd4add5e",
    ),
    (
        "usr/lib/x86_64-linux-gnu/wine/x86_64-windows/rtworkq.dll",
        "/windows/system32/rtworkq.dll",
        "a1c22835f516e1ed7de97e2f69a0474dba529dc761254c8a180e373782915777",
    ),
];

/// As partes do Wine compiladas para o Fusao, com uma versão mais nova do vkd3d: a do pacote
/// recusa os sombreadores dos jogos atuais (DXIL). `terceiros/LEIAME.md` diz como foram feitas.
const BUILT: [&str; 2] = ["dxgi.dll", "wined3d.dll"];

/// Os arquivos do Wine, com os caminhos que terão no disco de dados.
pub fn wine() -> Res<Vec<(String, Vec<u8>)>> {
    let kept = |source: &str| Path::new(CACHE).join(format!("wine-{}", source.rsplit('/').next().unwrap_or(source)));
    let read = || {
        let one = |&(source, target, hash): &(&str, &str, &str)| {
            let data = fs::read(kept(source)).ok().filter(|d| right(d, hash))?;
            Some((target.to_owned(), data))
        };
        let mut files = FROM_WINE.iter().map(one).collect::<Option<Vec<_>>>()?;
        for name in BUILT {
            files.push((format!("/windows/system32/{name}"), fs::read(Path::new("terceiros").join(name)).ok()?));
        }
        Some(files)
    };
    if let Some(files) = read() {
        return Ok(files);
    }
    fs::create_dir_all(CACHE)?;
    println!("Baixando as bibliotecas do Wine: 200 MB, só desta vez");
    let deb = download(WINE.0, WINE.1)?;
    let packed = data(&deb).ok_or("pacote em formato inesperado")?;
    let mut tar = tar::Archive::new(ruzstd::decoding::StreamingDecoder::new(packed).map_err(|e| e.to_string())?);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().trim_start_matches("./").to_owned();
        if FROM_WINE.iter().any(|f| f.0 == path) {
            let mut b = Vec::new();
            entry.read_to_end(&mut b)?;
            fs::write(kept(&path), b)?;
        }
    }
    read().ok_or_else(|| "o pacote não tem os arquivos esperados".into())
}

/// Todos os arquivos, com os caminhos que terão no disco de dados.
pub fn files() -> Res<Vec<(String, Vec<u8>)>> {
    fs::create_dir_all(EXTRACTED)?;
    let sources = include_bytes!("../../docs/terceiros.md").to_vec();
    let mut out = vec![("/usr/share/doc/terceiros.md".into(), sources)];
    for (path, hash) in PACKAGES {
        let package = package(path, hash).map_err(|e| format!("{path}: {e}"))?;
        out.extend(extract(&package).map_err(|e| format!("{path}: {e}"))?);
    }
    let (mut authorities, mut out): (Vec<_>, Vec<_>) = out.into_iter().partition(|f| f.0[1..].starts_with(AUTHORITIES));
    authorities.sort();
    let together: Vec<u8> = authorities.into_iter().flat_map(|f| f.1).collect();
    out.extend(TOGETHER.map(|path| (path.to_owned(), together.clone())));
    for (path, data) in &out {
        if let Some(name) = path.strip_prefix(TARGET) {
            fs::write(format!("{EXTRACTED}{name}"), data)?;
        }
    }
    Ok(out)
}

fn right(data: &[u8], hash: &str) -> bool {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect::<String>() == hash
}

fn package(path: &str, hash: &str) -> Res<Vec<u8>> {
    let kept = Path::new(CACHE).join(path.rsplit('/').next().unwrap_or(path));
    if let Ok(data) = fs::read(&kept)
        && right(&data, hash)
    {
        return Ok(data);
    }
    println!("Baixando {path}");
    let got = download(path, hash)?;
    fs::write(&kept, &got)?;
    Ok(got)
}

fn download(path: &str, hash: &str) -> Res<Vec<u8>> {
    let got = Command::new("curl").args(["-sSfL", "--max-time", "900", &format!("{SERVER}/{path}")]).output()?;
    if !got.status.success() {
        return Err(String::from_utf8_lossy(&got.stderr).trim().into());
    }
    if !right(&got.stdout, hash) {
        return Err("o conteúdo baixado não é o esperado".into());
    }
    Ok(got.stdout)
}

/// Um `.deb` é um arquivo `ar` com os dados em `data.tar.zst`.
fn data(deb: &[u8]) -> Option<&[u8]> {
    let mut rest = deb.strip_prefix(b"!<arch>\n")?;
    loop {
        let (header, body) = rest.split_at_checked(60)?;
        let size: usize = str::from_utf8(&header[48..58]).ok()?.trim().parse().ok()?;
        let content = body.get(..size)?;
        if header.starts_with(b"data.tar.zst") {
            return Some(content);
        }
        rest = body.get(size.next_multiple_of(2)..)?;
    }
}

fn extract(deb: &[u8]) -> Res<Vec<(String, Vec<u8>)>> {
    let packed = data(deb).ok_or("pacote em formato inesperado")?;
    let mut tar = tar::Archive::new(ruzstd::decoding::StreamingDecoder::new(packed).map_err(|e| e.to_string())?);
    let (mut libraries, mut links, mut out) = (BTreeMap::new(), BTreeMap::new(), Vec::new());
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().trim_start_matches("./").to_owned();
        let kind = entry.header().entry_type();
        let library = path.strip_prefix(SOURCE).and_then(|p| p.strip_prefix('/'));
        if let Some(name) = library.filter(|n| !n.contains('/') && n.contains(".so.")) {
            if kind.is_symlink() {
                let to = entry.link_name()?.ok_or("atalho vazio")?.to_string_lossy().into_owned();
                links.insert(name.to_owned(), to);
            } else if kind.is_file() {
                let mut b = Vec::new();
                entry.read_to_end(&mut b)?;
                libraries.insert(name.to_owned(), b);
            }
        } else if let Some(name) = path.strip_prefix(FONTS).filter(|n| kind.is_file() && n.ends_with(".ttf")) {
            let mut b = Vec::new();
            entry.read_to_end(&mut b)?;
            out.push((format!("{FONTS_TARGET}/{name}"), b));
        } else if kind.is_file()
            && (path == SHELL
                || path.starts_with(LOCALE)
                || path.starts_with(AUTHORITIES)
                || path.starts_with("usr/share/doc/") && path.ends_with("/copyright"))
        {
            let mut b = Vec::new();
            entry.read_to_end(&mut b)?;
            out.push((if path == SHELL { "/usr/bin/sh".into() } else { format!("/{path}") }, b));
        }
    }
    // O disco não tem atalhos: a biblioteca fica só com o nome que os programas pedem.
    let real: BTreeSet<_> = links.values().cloned().collect();
    for (name, to) in links {
        libraries.insert(name, libraries.get(&to).ok_or("atalho para outro pacote")?.clone());
    }
    libraries.retain(|name, _| !real.contains(name));
    for (name, b) in libraries {
        let folder = if name == LOADER { "/lib64" } else { TARGET };
        out.push((format!("{folder}/{name}"), b));
    }
    Ok(out)
}
