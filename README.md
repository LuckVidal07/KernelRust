# Fusao

Sistema operacional novo, em Rust, para PCs x86_64. O objetivo do projeto é
executar programas de Windows e de Linux de forma nativa.

**Situação:** primeira etapa. O kernel inicia por UEFI numa máquina virtual, passa
no próprio autoteste e abre um console. Ainda **não** executa programas.

Todo o código é original, escrito a partir de documentação pública (manuais da
Intel e da AMD, especificação UEFI, formatos ELF e PE). Nenhum código-fonte do
Windows foi usado ou consultado.

## Iniciar no Windows

**QEMU:** instale o [QEMU para Windows](https://www.qemu.org/download/#windows) e, nesta pasta:

    powershell -ExecutionPolicy Bypass -File iniciar-vm.ps1

**VirtualBox:** crie uma máquina "Other/Unknown (64-bit)", marque **Enable EFI**
e use `dist/fusao.vhd` como disco existente.

No console, digite `ajuda`.

## Compilar e testar

Requer [Rust](https://rustup.rs) e, para `rodar` e `testar`, o QEMU.

    cargo xtask imagem   # gera dist/fusao.img e dist/fusao.vhd
    cargo xtask rodar    # gera e abre no QEMU
    cargo xtask testar   # inicia três máquinas virtuais e confere o autoteste
    cargo test           # testes que não precisam de máquina virtual

## Pastas

| Pasta | Conteúdo |
|---|---|
| `loader` | Carregador UEFI |
| `kernel` | Kernel |
| `crates/base` | Memória, tabelas de páginas e leitura de ELF, testáveis fora do kernel |
| `crates/abi` | Contrato das camadas NT e Linux |
| `xtask` | Geração do disco e testes |

Decisões e próximos passos: [docs/arquitetura.md](docs/arquitetura.md).
