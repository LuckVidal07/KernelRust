//! A sandbox de cada programa: quem recebe qual, e as permissões guardadas no disco.
//!
//! O console é de quem usa o computador e fica fora de qualquer sandbox, assim como as
//! `TOOLS` que ele chama. Todo outro programa começa dentro da sua, e o que ele iniciar
//! fica na mesma: nenhum programa sai de uma sandbox chamando outro.

use crate::area::{self, Wish};
use crate::disk::{self, Shared};
use crate::println;
use crate::sync::Lock;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use fs::{Files, FsError};
use sandbox::{Access, Notes, OWN, PRIVATE, RULES, Rules, SYSTEM, Space, View};

/// Programas do disco de boot que servem de console, ou o substituem, e têm o mesmo acesso
/// que ele.
const TOOLS: [&str; 2] = ["cmd.exe", "gerente.exe"];

/// Programas que já rodaram, e se já houve aviso de que tentaram gravar na própria pasta.
/// A posição, a partir de 1, é o número da sandbox.
static APPS: Lock<Vec<(String, bool)>> = Lock::new(Vec::new());

/// Não mostra os avisos de acesso recusado, que os testes provocam de propósito.
pub static QUIET: AtomicBool = AtomicBool::new(false);

pub struct Sandbox {
    pub number: u32,
    app: String,
    /// Pode usar a placa de vídeo.
    pub video: bool,
    /// Pode usar a rede.
    pub network: bool,
    /// Tentou usá-la sem poder.
    pub wanted_network: AtomicBool,
    space: Arc<Space>,
    refused: Lock<Vec<(String, Access)>>,
}

impl Sandbox {
    /// A sandbox do programa em `path`, com as permissões de `rules`.
    pub fn new(path: &str, rules: &Rules) -> Arc<Self> {
        let app = String::from(sandbox::app_of(path));
        let number = {
            let mut apps = APPS.lock();
            let known = apps.iter().position(|a| sandbox::same_path(&a.0, &app));
            known.unwrap_or_else(|| {
                apps.push((app.clone(), false));
                apps.len() - 1
            }) as u32
                + 1
        };
        if let Some(name) = sandbox::private_name(&app) {
            // Sem disco, ou com ele cheio, o programa fica sem as pastas dele.
            let base = alloc::format!("{PRIVATE}/{name}");
            for folder in [PRIVATE, SYSTEM, &base] {
                let _ = Shared.create_dir(folder);
            }
            for (_, folder) in OWN {
                let _ = Shared.create_dir(&alloc::format!("{base}/{folder}"));
            }
        }
        let space = Arc::new(Space::new(&app, rules, &mut Shared));
        Arc::new(Self {
            number,
            video: rules.video(&app),
            network: rules.network(&app),
            wanted_network: AtomicBool::new(false),
            app,
            space,
            refused: Lock::new(Vec::new()),
        })
    }
}

impl Sandbox {
    /// Tentou usar a placa de vídeo sem poder.
    pub fn want_video(&self) {
        if !QUIET.load(Ordering::Relaxed) {
            area::wish(&self.app, Wish::Video);
        }
    }
}

impl Drop for Sandbox {
    /// Quando o último processo termina, conta o que foi recusado e como liberar.
    fn drop(&mut self) {
        if QUIET.load(Ordering::Relaxed) {
            return;
        }
        if self.wanted_network.load(Ordering::Relaxed) {
            println!("Sandbox: {} tentou usar a rede e foi impedido.", self.app);
            println!("  Para liberar: permitir \"{}\" usar rede", self.app);
            area::wish(&self.app, Wish::Network);
        }
        // Consultar o disco pode ceder a vez, então a trava não pode ficar presa.
        let refused = core::mem::take(&mut *self.refused.lock());
        for (path, access) in &refused {
            let kind = access;
            let (tried, access) = match access {
                Access::Read => ("ler", "ler"),
                Access::Write => ("gravar em", "gravar"),
            };
            println!("Sandbox: {} tentou {tried} {path} e foi impedido.", self.app);
            // Para criar algo, a permissão é da pasta; a do disco inteiro não se sugere.
            let mut place = path.as_str();
            if Shared.stat(place).is_err() {
                place = place.rsplit_once('/').map_or("", |p| p.0);
            }
            if place.is_empty() || Shared.stat(place).is_err() {
                continue;
            }
            println!("  Para liberar: permitir \"{}\" {access} \"{place}\"", self.app);
            area::wish(&self.app, Wish::Path(*kind, place.into()));
        }
    }
}

/// Anota as recusas de uma sandbox; sem ela, não há recusas.
pub struct Log(pub Option<Arc<Sandbox>>);

impl Notes for Log {
    fn refused(&self, path: &str, access: Access) {
        const MOST: usize = 3;
        let Some(s) = &self.0 else { return };
        // Muitos tentam guardar um cache ao lado do programa: um aviso para tudo basta.
        let mut path = path;
        if access == Access::Write && sandbox::inside(path, &s.app).is_some() {
            path = &s.app;
            let mut apps = APPS.lock();
            let told = apps.get_mut(s.number as usize - 1).map(|a| &mut a.1);
            if told.is_none_or(|t| core::mem::replace(t, true)) {
                return;
            }
        }
        // O texto vem do programa e vai para a tela.
        if path.contains(|c: char| c.is_control() || c == '"') || path.len() > 200 {
            return;
        }
        let path = String::from(path);
        let mut list = s.refused.lock();
        // Quem não acha um arquivo costuma procurar a pasta dele em seguida.
        if list.len() < MOST && !list.iter().any(|(p, a)| sandbox::inside(p, &path).is_some() && *a == access) {
            list.push((path, access));
        }
    }
}

pub type Disk = View<Shared, Log>;

/// O disco como a sandbox o mostra; inteiro, se não houver uma.
pub fn view(sandbox: Option<&Arc<Sandbox>>) -> Disk {
    View { space: sandbox.map(|s| s.space.clone()), files: Shared, notes: Log(sandbox.cloned()) }
}

/// É uma ferramenta do sistema, e não um arquivo do disco com o mesmo caminho? Só vale na
/// pasta do sistema, onde nenhum programa grava.
pub fn is_tool(path: &str) -> bool {
    let name = sandbox::inside(path, "/windows/system32");
    name.is_some_and(|n| TOOLS.iter().any(|t| t.eq_ignore_ascii_case(n))) && disk::from_boot(path)
}

/// As permissões guardadas. Sem o arquivo, ou se ele não puder ser lido, não há nenhuma.
pub fn rules() -> Rules {
    let data = disk::read_file(&mut Shared, RULES, 1 << 16).unwrap_or_default();
    Rules::parse(&String::from_utf8_lossy(&data))
}

pub fn save(rules: &Rules) -> Result<(), FsError> {
    if let Err(e) = Shared.create_dir(SYSTEM)
        && e != FsError::Exists
    {
        return Err(e);
    }
    disk::write_file(RULES, rules.text().as_bytes())
}
