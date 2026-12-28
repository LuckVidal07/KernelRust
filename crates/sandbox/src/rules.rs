//! Permissões dadas por quem usa o computador, em um arquivo de texto: uma por linha, com
//! `ler` ou `gravar`, o programa e a pasta liberada, separados por tabulação. `usar`, o
//! programa e `video` ou `rede` liberam a placa de vídeo ou a rede.

use crate::{Access, same_path};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub app: String,
    pub access: Access,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub paths: Vec<Rule>,
    /// Programas que podem usar a placa de vídeo. Sem isso, ela é negada.
    pub video: Vec<String>,
    /// Programas que podem usar a rede.
    pub network: Vec<String>,
}

fn valid(path: &str) -> bool {
    path.starts_with('/') && !path.contains(|c: char| c.is_control())
}

impl Rules {
    /// Linhas que não estiverem no formato são ignoradas: na dúvida, nada é liberado.
    pub fn parse(text: &str) -> Self {
        let mut rules = Self::default();
        for line in text.lines() {
            let mut fields = line.split('\t');
            let (Some(access), Some(app), Some(path), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let access = match access {
                "ler" => Access::Read,
                "gravar" => Access::Write,
                "usar" if path == "video" => {
                    rules.allow_video(app);
                    continue;
                }
                "usar" if path == "rede" => {
                    rules.allow_network(app);
                    continue;
                }
                _ => continue,
            };
            rules.allow(app, access, path);
        }
        rules
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for app in &self.video {
            let _ = writeln!(out, "usar\t{app}\tvideo");
        }
        for app in &self.network {
            let _ = writeln!(out, "usar\t{app}\trede");
        }
        for r in &self.paths {
            let access = if r.access == Access::Write { "gravar" } else { "ler" };
            let _ = writeln!(out, "{access}\t{}\t{}", r.app, r.path);
        }
        out
    }

    /// Libera uma pasta ou arquivo. A permissão nova substitui a anterior do mesmo lugar.
    pub fn allow(&mut self, app: &str, access: Access, path: &str) -> bool {
        if !valid(app) || !valid(path) {
            return false;
        }
        self.block(app, path);
        self.paths.push(Rule { app: app.into(), access, path: path.into() });
        true
    }

    /// Retira uma permissão. `false` se não havia.
    pub fn block(&mut self, app: &str, path: &str) -> bool {
        let before = self.paths.len();
        self.paths.retain(|r| !same_path(&r.app, app) || !same_path(&r.path, path));
        self.paths.len() < before
    }

    pub fn allow_video(&mut self, app: &str) -> bool {
        if valid(app) && !self.video(app) {
            self.video.push(app.into());
        }
        valid(app)
    }

    /// Retira a permissão de vídeo. `false` se não havia.
    pub fn block_video(&mut self, app: &str) -> bool {
        let before = self.video.len();
        self.video.retain(|a| !same_path(a, app));
        self.video.len() < before
    }

    pub fn video(&self, app: &str) -> bool {
        self.video.iter().any(|a| same_path(a, app))
    }

    pub fn allow_network(&mut self, app: &str) -> bool {
        if valid(app) && !self.network(app) {
            self.network.push(app.into());
        }
        valid(app)
    }

    /// Retira a permissão de rede. `false` se não havia.
    pub fn block_network(&mut self, app: &str) -> bool {
        let before = self.network.len();
        self.network.retain(|a| !same_path(a, app));
        self.network.len() < before
    }

    pub fn network(&self, app: &str) -> bool {
        self.network.iter().any(|a| same_path(a, app))
    }

    pub fn of(&self, app: &str) -> impl Iterator<Item = &Rule> {
        self.paths.iter().filter(move |r| same_path(&r.app, app))
    }
}
