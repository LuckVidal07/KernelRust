# Fusao

Sistema operacional novo, em Rust, para PCs x86_64. O objetivo do projeto é
executar programas de Windows e de Linux de forma nativa.

**Situação (0.2.0):** o kernel inicia por UEFI numa máquina virtual, passa no
próprio autoteste e executa programas Linux estáticos de console, isolados e ao
mesmo tempo. Ainda **não** executa programas de Windows, nem programas Linux que
dependam de bibliotecas compartilhadas, arquivos, rede ou janelas.

Todo o código é original, escrito a partir de documentação pública (manuais da
Intel e da AMD, especificação UEFI, formatos ELF e PE). Nenhum código-fonte do
Windows foi usado ou consultado.

## Iniciar no Windows

**QEMU:** instale o [QEMU para Windows](https://www.qemu.org/download/#windows) e, nesta pasta:

    powershell -ExecutionPolicy Bypass -File iniciar-vm.ps1

**VirtualBox:** crie uma máquina "Other/Unknown (64-bit)", marque **Enable EFI**
e use `dist/fusao.vhd` como disco existente.

No console, digite `ajuda`. Para começar:

    ola Lucas
    contador A & contador B
    violar kernel

## Rodar outros programas Linux

Só servem executáveis x86_64 **estáticos**. Coloque-os na pasta `extras` antes de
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
| `crates/nt` | Camada NT, ainda vazia |
| `programas` | Programas Linux de exemplo e de teste |
| `xtask` | Geração do disco e testes |

Decisões e próximos passos: [docs/arquitetura.md](docs/arquitetura.md).
