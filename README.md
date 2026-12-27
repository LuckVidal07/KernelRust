# Fusao

Sistema operacional novo, em Rust, para PCs x86_64. O objetivo do projeto é
executar programas de Windows e de Linux de forma nativa.

**Situação (0.3.0):** o kernel inicia por UEFI numa máquina virtual, passa no
próprio autoteste e executa programas de console de 64 bits, de Linux e de Windows,
isolados e ao mesmo tempo. Ainda **não** há janelas, arquivos, rede, threads nem
programas de 32 bits. No Linux, só rodam programas estáticos.

Todo o código é original, escrito a partir de documentação pública (manuais da
Intel e da AMD, especificação UEFI, formatos ELF e PE, documentação do Win32). Nenhum código-fonte do
Windows foi usado ou consultado.

## Iniciar no Windows

**QEMU:** instale o [QEMU para Windows](https://www.qemu.org/download/#windows) e, nesta pasta:

    powershell -ExecutionPolicy Bypass -File iniciar-vm.ps1

**VirtualBox:** crie uma máquina "Other/Unknown (64-bit)", marque **Enable EFI**
e use `dist/fusao.vhd` como disco existente.

No console, digite `ajuda`. Para começar:

    ola Lucas
    ola.exe Lucas
    ola & ola.exe
    violar.exe kernel

## Rodar outros programas

Servem executáveis Linux x86_64 **estáticos** e programas de console do Windows de
64 bits que usem só `kernel32`, `msvcrt` e `ntdll`, como os feitos com MinGW. Se um
programa chamar uma função que ainda não existe, o sistema diz qual é. Coloque-os na pasta `extras` antes de
`cargo xtask imagem`, ou copie-os para `fusao/programas` dentro do disco. O nome
do arquivo vira o comando.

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
| `crates/abi` | Contrato entre o kernel e as camadas |
| `crates/linux` | Camada Linux |
| `crates/nt` | Camada NT, parte do kernel |
| `crates/ntabi` | Fronteira entre a nossa `ntdll` e o kernel |
| `windows` | DLLs do sistema e programas Windows de exemplo |
| `programas` | Programas Linux de exemplo e de teste |
| `xtask` | Geração do disco e testes |

Decisões e próximos passos: [docs/arquitetura.md](docs/arquitetura.md).
