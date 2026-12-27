# Fusao

Sistema operacional novo, em Rust, para PCs x86_64. O objetivo do projeto é
executar programas de Windows e de Linux de forma nativa.

**Situação (0.7.0):** o kernel inicia por UEFI numa máquina virtual, passa no
próprio autoteste e executa programas de console de 64 bits, de Linux e de Windows,
isolados e ao mesmo tempo. Programas dos dois sistemas podem usar várias threads e
leem e gravam os mesmos arquivos em um disco SATA. Do lado Windows, rodam programas já
compilados com o Visual C++ atual, como Python 3.13 (com numpy), ruff e uv. Ainda
**não** há janelas, rede, programas de 32 bits nem um programa que inicia outro. No
Linux, só rodam programas estáticos.

Todo o código é original, escrito a partir de documentação pública (manuais da
Intel e da AMD, especificação UEFI, formatos ELF e PE, documentação do Win32). Nenhum código-fonte do
Windows foi usado ou consultado.

## Iniciar no Windows

**QEMU:** instale o [QEMU para Windows](https://www.qemu.org/download/#windows) e, nesta pasta:

    powershell -ExecutionPolicy Bypass -File iniciar-vm.ps1

**VirtualBox:** crie uma máquina "Other/Unknown (64-bit)", marque **Enable EFI**
e use `dist/fusao.vhd` como disco existente.

No console, digite `ajuda`. Para começar:

    ola Maria
    ola.exe Maria
    ola & ola.exe
    threads.exe & threads
    excecoes.exe
    biblioteca.exe
    violar.exe kernel

`threads`, `excecoes.exe` e `biblioteca.exe` são testes: não mostram nada quando dá tudo certo.

## Arquivos

O disco de dados é `/` para programas Linux e `C:\` para programas Windows. O que um
grava, o outro lê, e continua lá depois de reiniciar.

    mostrar /documentos/leia-me.txt
    arquivos.exe gravar C:\tmp\teste.txt
    arquivos ler /tmp/teste.txt
    listar /tmp

`ajuda` lista os outros comandos (`disco`, `entrar`, `copiar`, `mover`, `apagar`).

**Use só em máquina virtual.** O kernel grava apenas em uma partição de dados chamada
"Fusao dados", nunca formata nada e não acessa outros discos ou partições, mas ainda
não foi testado em um computador de verdade.

`cargo xtask imagem` e `cargo xtask rodar` recriam `dist/fusao.img` do zero: guarde
antes o que quiser manter.

## Rodar outros programas

Servem executáveis Linux x86_64 **estáticos** e programas de console do Windows de
64 bits, feitos com Visual C++, Rust, Clang ou MinGW. As bibliotecas do Visual C++
(`ucrtbase`, `vcruntime140`) já fazem parte do sistema, em versão própria: não é preciso
instalar nada da Microsoft. Se um programa chamar uma função que ainda não existe, o
sistema diz qual é.

Ainda não rodam os que usam `iostream` ou `locale` pela `msvcp140.dll` (como o
clang-format) nem o que depende de iniciar outro programa: o ninja lista o que faria, mas
não compila, e o cmake só executa roteiros (`-P`).

Copie-os para a partição "Fusao dados", junto com as DLLs que trouxerem, e chame-os
pelo caminho, como `/prog/meu.exe`. Ou coloque-os na pasta `extras` antes de
`cargo xtask imagem`: o nome do arquivo vira o comando.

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
| `crates/fs` | FAT32, partições e cache de disco |
| `crates/abi` | Contrato entre o kernel e as camadas |
| `crates/linux` | Camada Linux |
| `crates/nt` | Camada NT, parte do kernel |
| `crates/ntabi` | Fronteira entre a nossa `ntdll` e o kernel |
| `windows` | DLLs do sistema e programas Windows de exemplo |
| `programas` | Programas Linux de exemplo e de teste |
| `xtask` | Geração do disco e testes |

Decisões e próximos passos: [docs/arquitetura.md](docs/arquitetura.md).
