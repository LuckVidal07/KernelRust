# Fusao

Sistema operacional novo, em Rust, para PCs x86_64. O objetivo do projeto é
executar programas de Windows e de Linux de forma nativa.

**Situação (0.9.0):** o kernel inicia por UEFI numa máquina virtual, passa no
próprio autoteste e executa programas de console de 64 bits, de Linux e de Windows,
isolados e ao mesmo tempo. Programas dos dois sistemas podem usar várias threads e
leem e gravam os mesmos arquivos em um disco SATA. Um programa pode iniciar outro, também
do outro sistema, e trocar dados com ele por canos. Cada programa roda em uma sandbox, no
estilo do Flatpak, e só alcança o que você permitir. Do lado Windows, rodam programas já
compilados com o Visual C++ atual, como Python 3.13 (com numpy), ruff, uv, cmake e
ninja. Ainda **não** há janelas, rede nem programas de 32 bits. No Linux, só rodam
programas estáticos.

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
    cmd
    cmd /c "C:\bin\ola & ola.exe"

`threads`, `processos`, `excecoes.exe` e `biblioteca.exe` são testes: não mostram nada quando
dá tudo certo. `cmd` abre um interpretador como o do Windows; `exit` volta ao console.
`tarefas` lista os programas em execução, e `encerrar NÚMERO` encerra um deles.

## Arquivos

O disco de dados é `/` para programas Linux e `C:\` para programas Windows. O que um
grava, o outro lê, e continua lá depois de reiniciar.

    mostrar /documentos/leia-me.txt
    permitir arquivos.exe gravar /documentos
    permitir arquivos ler /documentos
    arquivos.exe gravar C:\documentos\teste.txt
    arquivos ler /documentos/teste.txt
    listar /documentos

`ajuda` lista os outros comandos (`disco`, `entrar`, `copiar`, `mover`, `apagar`).

**Use só em máquina virtual.** O kernel grava apenas em uma partição de dados chamada
"Fusao dados", nunca formata nada e não acessa outros discos ou partições, mas ainda
não foi testado em um computador de verdade.

`cargo xtask imagem` e `cargo xtask rodar` recriam `dist/fusao.img` do zero: guarde
antes o que quiser manter.

## Permissões

Um programa, de Windows ou de Linux, começa vendo só:

- a pasta em que ele está, e as pastas do sistema (`/bin` e `/windows`), sem poder gravar;
- uma pasta temporária (`/tmp`) e uma pessoal (`/users/usuario`) que são só dele. Você as
  encontra em `/sandbox`.

O resto do disco e os outros programas em execução não existem para ele. Quando ele tenta
alcançar algo que existe, o console mostra o comando que libera:

    permitir /py ler /documentos
    permitir /py gravar /projetos
    permissoes
    bloquear /py /documentos

A permissão vale para todos os programas da pasta indicada, a partir da próxima vez que
forem iniciados, e também para os programas que eles iniciarem.

A placa de vídeo também é negada até você a liberar, com `permitir PROGRAMA usar video`.
`bloquear PROGRAMA video` desfaz isso.

## Rodar outros programas

Servem executáveis Linux x86_64 **estáticos** e programas de console do Windows de
64 bits, feitos com Visual C++, Rust, Clang ou MinGW. As bibliotecas do Visual C++
(`ucrtbase`, `vcruntime140`) já fazem parte do sistema, em versão própria: não é preciso
instalar nada da Microsoft. Se um programa chamar uma função que ainda não existe, o
sistema diz qual é.

Ainda não rodam os que usam `iostream` ou `locale` pela `msvcp140.dll` (como o
clang-format) nem o que depende de rede. O cmake e o ninja já compilam projetos em C com
um compilador que rode aqui, como o TCC.

Copie-os para a partição "Fusao dados", junto com as DLLs que trouxerem, e chame-os
pelo caminho, como `/prog/meu.exe`. Dê uma pasta a cada programa: soltos na raiz ou em
`/documentos`, eles não veem as DLLs ao lado. Ou coloque-os na pasta `extras` antes de
`cargo xtask imagem`: o nome do arquivo vira o comando.

## Compilar e testar

Requer [Rust](https://rustup.rs) e, para `rodar` e `testar`, o QEMU.

    cargo xtask imagem   # gera dist/fusao.img e dist/fusao.vhd
    cargo xtask rodar    # gera e abre no QEMU
    cargo xtask testar   # inicia quatro máquinas virtuais e confere o autoteste
    cargo test           # testes que não precisam de máquina virtual

### Com Vulkan

    cargo xtask rodar vulkan    # depois, digite "vulkan" no console do Fusao
    cargo xtask testar vulkan

O comando `vulkan` mostra um triângulo girando, desenhado pelo Vulkan do computador
hospedeiro. Um programa de teste faz o mesmo desenho de dentro da sandbox, pela interface
normal do Vulkan:

    permitir triangulo.exe usar video
    triangulo.exe

Ele mostra o nome da placa e nada mais, se o resultado estiver certo. **Jogos ainda não
rodam**: programas já usam a `vulkan-1.dll`, mas só para desenhar em memória. Faltam as janelas
e a `d3d12.dll`, que são as próximas etapas de [docs/graficos.md](docs/graficos.md).

O hospedeiro precisa ser Linux (a documentação do QEMU pede o 6.13 ou mais novo), com
QEMU 10.2.2 ou mais novo, `virglrenderer` com Venus e um driver com Vulkan 1.3. Serve o
`lavapipe`, do Mesa, que dispensa placa de vídeo. O QEMU 10.2.1 fecha sozinho durante o
teste, por um defeito dele já corrigido.

## Pastas

| Pasta | Conteúdo |
|---|---|
| `loader` | Carregador UEFI |
| `kernel` | Kernel |
| `crates/base` | Memória, tabelas de páginas e leitura de ELF, testáveis fora do kernel |
| `crates/fs` | FAT32, partições e cache de disco |
| `crates/cmd` | Linguagem do `cmd.exe` |
| `crates/venus` | Comandos do Vulkan para a placa da máquina virtual |
| `crates/sandbox` | O que cada programa pode alcançar no disco, e as permissões |
| `crates/abi` | Contrato entre o kernel e as camadas |
| `crates/linux` | Camada Linux |
| `crates/nt` | Camada NT, parte do kernel |
| `crates/ntabi` | Fronteira entre a nossa `ntdll` e o kernel |
| `windows` | DLLs do sistema e programas Windows de exemplo |
| `ferramentas` | Gerador da tabela do Vulkan |
| `programas` | Programas Linux de exemplo e de teste |
| `xtask` | Geração do disco e testes |

Decisões e próximos passos: [docs/arquitetura.md](docs/arquitetura.md) e, para Vulkan e
DirectX 12, [docs/graficos.md](docs/graficos.md).
