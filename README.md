# Fusao

Sistema operacional novo, em Rust, para PCs x86_64. O objetivo do projeto é
executar programas de Windows e de Linux de forma nativa.

**Situação (0.16.0):** o kernel inicia por UEFI, de um disco SATA ou NVMe ou de um pendrive, passa no
próprio autoteste em máquinas virtuais e executa programas de console de 64 bits, de Linux e de Windows,
isolados, ao mesmo tempo e em todos os núcleos do processador. Programas dos dois sistemas podem
usar várias threads e
leem e gravam os mesmos arquivos. Um programa pode iniciar outro, também
do outro sistema, e trocar dados com ele por canos, memória dividida ou, no Linux,
soquetes locais. Cada programa roda em uma sandbox, no
estilo do Flatpak, e só alcança o que você permitir. Do lado Windows, rodam programas já
compilados com o Visual C++ atual, como Python 3.13 (com numpy), ruff, uv, cmake e
ninja. No Linux, rodam programas comuns do Ubuntu, com as bibliotecas dinâmicas
deles, como bash, git, make, Python 3.14, perl e sqlite. Programas Windows já abrem janelas,
com mouse e teclado, menus, listas e janelas de abrir arquivo. Há rede com placas
Realtek, que cada programa só usa com permissão, e som nos programas Windows, pelas saídas da
placa-mãe. Ainda **não** há programas de 32 bits.

Todo o código é original, escrito a partir de documentação pública (manuais da
Intel e da AMD, especificação UEFI, formatos ELF e PE, documentação do Win32). Nenhum código-fonte do
Windows foi usado ou consultado.

## Iniciar no Windows

**QEMU:** instale o [QEMU para Windows](https://www.qemu.org/download/#windows) e, nesta pasta:

    powershell -ExecutionPolicy Bypass -File iniciar-vm.ps1

**VirtualBox:** crie uma máquina "Other/Unknown (64-bit)", marque **Enable EFI**
e use `dist/fusao.vhd` como disco existente. Lá não há rede: ela só oferece placas de outras
marcas.

## Usar

Embaixo fica a barra de tarefas. O botão **Fusao**, ou a tecla Windows, abre o menu: digite parte
do nome de um programa para achá-lo, e Enter o abre. Win+E abre os arquivos, e Win+D minimiza tudo
e mostra o console, que é o fundo da tela. À direita fica o volume: arraste a régua, use a roda do
mouse sobre ela ou clique no alto-falante para calar. As teclas de volume também funcionam.

- **Arquivos** abre, copia, move, renomeia e apaga. Não há lixeira: o que é apagado não volta.
- Um arquivo de texto abre no **Bloco de notas**, que pode mudar aquele arquivo e a pasta
  `Documentos`.
- Programas de janela guardados em `C:\programas\NOME`, ou em uma pasta na raiz do disco, aparecem
  sozinhos no menu. Os de console, de Windows ou de Linux, rodam no console.
- Quando um programa aberto assim tenta usar a rede, a placa de vídeo ou uma pasta sem poder, o
  sistema impede e pergunta se você quer permitir. A permissão vale da próxima vez que ele abrir.

O autoteste roda no primeiro início de cada versão em cada computador. Para repeti-lo, digite
`testes`.

### No console

Digite `ajuda`. Para começar:

    ola Maria
    ola.exe Maria
    ola & ola.exe
    threads.exe & threads
    nucleos medir
    excecoes.exe
    biblioteca.exe
    violar.exe kernel
    cmd
    cmd /c "C:\bin\ola & ola.exe"
    janela.exe
    controles.exe
    som.exe teste
    volume 50

`nucleos medir` mostra quanto se ganha com mais núcleos. `threads`, `processos`, `eventos`, `locais`, `dinamico`, `excecoes.exe` e `biblioteca.exe` são testes: não
mostram nada quando dá tudo certo. `cmd` abre um interpretador como o do Windows; `exit` volta ao console.

`janela.exe` abre uma janela com botões e uma área para desenhar com o mouse. Arraste-a pelo
título. Alt+Tab passa por todas as janelas e pelo console, e Alt+F4 fecha a que está em uso.

`som.exe teste` toca algumas notas, e `som.exe ARQUIVO.wav` toca um arquivo. Sem ouvir nada, veja
[docs/testar-no-pc.md](docs/testar-no-pc.md).

`controles.exe` mostra menus, uma árvore, uma lista e o calendário, e abre as janelas de escolher
arquivo e cor.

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

O kernel grava apenas na partição "Fusao dados" do disco de onde iniciou e nunca formata nada.
Iniciado por USB, não acessa os discos internos.

## Rede

Com uma placa de rede Realtek (RTL8111/8168 ou RTL8139C+), por cabo, o endereço vem sozinho do roteador:

    rede                     # placa, cabo, endereços e servidores de nomes
    ping 1.1.1.1

Nenhum programa sai para a rede sem permissão. Sem ela, ele só conversa consigo mesmo e com os
programas que iniciar:

    permitir /usr/bin/curl usar rede
    bloquear /usr/bin/curl rede

Foram testados curl, git, Node.js e Python do Ubuntu, e Python e uv do Windows, com HTTPS. O disco
traz a lista de autoridades de certificados da Mozilla, usada pelos dois sistemas.

## Testar em um PC de verdade

Já dá para tentar, por pendrive, mas ninguém tentou ainda. Leia antes os riscos e o passo a
passo em [docs/testar-no-pc.md](docs/testar-no-pc.md).

    hardware                 # peças e dispositivos USB encontrados
    teclado abnt2            # ou internacional (o padrão) ou americano; a escolha fica gravada
    registro                 # grava o diagnóstico em /sistema/registro.txt
    desligar
    reiniciar

`cargo xtask imagem` e `cargo xtask rodar` recriam `dist/fusao.img` do zero: guarde
antes o que quiser manter.

## Permissões

Um programa, de Windows ou de Linux, começa vendo só:

- a pasta em que ele está, e as pastas do sistema (`/bin`, `/usr`, `/lib`, `/lib64` e
  `/windows`), sem poder gravar;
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

Servem programas de 64 bits, de console ou com janelas: executáveis Linux x86_64, estáticos ou dinâmicos, e
programas de Windows feitos com Visual C++, Rust, Clang ou MinGW. As bibliotecas do Visual C++
(`ucrtbase`, `vcruntime140`) já fazem parte do sistema, em versão própria: não é preciso
instalar nada da Microsoft. Se um programa chamar uma função que ainda não existe, o
sistema diz qual é.

A `msvcp140`, com `iostream` e `locale`, é a do Wine.

Ainda não rodam os que confiam ao Windows a conferência de certificados e os que usem OpenGL,
DirectX até o 11 ou objetos COM, como muitos dos programas grandes com janelas.
O cmake e o ninja já compilam projetos em C com
um compilador que rode aqui, como o TCC.

Copie-os para a partição "Fusao dados", junto com as DLLs que trouxerem, e chame-os
pelo caminho, como `/prog/meu.exe`. Dê uma pasta a cada programa: soltos na raiz ou em
`/documentos`, eles não veem as DLLs ao lado. Ou coloque-os na pasta `extras` antes de
`cargo xtask imagem`: o nome do arquivo vira o
comando. Uma pasta dentro de `extras` vai inteira para a raiz da partição de dados, como
`extras/jogo/jogo.exe`, chamado por `/jogo/jogo.exe`.

### Programas do Linux

O disco já traz as bibliotecas que quase todos pedem (glibc, `libstdc++`, `libgcc_s`,
`libatomic`, `libtinfo` e `zlib`) e um `/bin/sh`, do Ubuntu 26.04. Para instalar outro
programa, copie os arquivos do pacote dele para as mesmas pastas da partição "Fusao dados":

- programas em `/usr/bin`, e aí basta chamar pelo nome;
- bibliotecas em `/lib/x86_64-linux-gnu`;
- o resto, como a biblioteca do Python, no lugar que tem no pacote (`/usr/lib`, `/usr/share`).

O FAT32 não tem atalhos: onde o pacote traz um (`libz.so.1 → libz.so.1.3.1`), copie o arquivo
com o nome do atalho. Se faltar uma biblioteca, o programa diz o nome dela. O que está em
`/usr` lê o próprio `/usr`, mas precisa de permissão para os seus arquivos:

    permitir bash gravar /projetos

O Node.js só roda com `--jitless`, porque páginas graváveis e executáveis são recusadas.

## Compilar e testar

Requer [Rust](https://rustup.rs) e, para `rodar` e `testar`, o QEMU.

    cargo xtask imagem   # gera dist/fusao.img e dist/fusao.vhd
    cargo xtask rodar    # gera e abre no QEMU
    cargo xtask testar   # inicia cinco máquinas virtuais e confere o autoteste
    cargo test           # testes que não precisam de máquina virtual

Na primeira vez, `xtask` baixa as bibliotecas do Linux do servidor do Ubuntu e confere o
SHA-256 de cada pacote. Sem internet, o disco é gerado sem elas, e só os programas dinâmicos do
Linux deixam de abrir. Baixa também as bibliotecas de controles, de DirectX 12 e de C++ do Wine,
que vêm em um pacote de 200 MB; só elas são guardadas. As bibliotecas não ficam neste
repositório, fora duas, em [terceiros](terceiros/LEIAME.md), compiladas para o Fusao. Versões, licenças e código-fonte estão em [docs/terceiros.md](docs/terceiros.md).

### Com Vulkan

    cargo xtask rodar vulkan    # depois, digite "vulkan" no console do Fusao
    cargo xtask testar vulkan

O comando `vulkan` mostra um triângulo girando, desenhado pelo Vulkan do computador
hospedeiro. Um programa de teste faz o mesmo desenho de dentro da sandbox, pela interface
normal do Vulkan:

    permitir triangulo.exe usar video
    triangulo.exe janela
    permitir directx.exe usar video
    directx.exe janela               # o mesmo, em DirectX 12

Sem `janela`, ele só confere o desenho e mostra o nome da placa. Programas
de outros que usam o SDL3 ou o motor ggez já abrem em DirectX 12, e nenhum jogo comercial foi
testado: veja [docs/graficos.md](docs/graficos.md). **Em um PC de
verdade não há Vulkan**, porque isso exige um driver próprio para a placa; lá, as janelas são
desenhadas pelo processador.

O hospedeiro precisa ser Linux (a documentação do QEMU pede o 6.13 ou mais novo), com
QEMU 10.2.2 ou mais novo, `virglrenderer` com Venus e um driver com Vulkan 1.3. Serve o
`lavapipe`, do Mesa, que dispensa placa de vídeo. O QEMU 10.2.1 fecha sozinho durante o
teste, por um defeito dele já corrigido.

## Pastas

| Pasta | Conteúdo |
|---|---|
| `loader` | Carregador UEFI |
| `kernel` | Kernel |
| `crates/base` | Memória, tabelas de páginas, disposições de teclado e leitura de ELF, testáveis fora do kernel |
| `crates/acpi` | Leitura das tabelas ACPI |
| `crates/usb` | Descritores, teclado, mouse e discos USB, testáveis fora do kernel |
| `crates/fs` | FAT32, partições e cache de disco |
| `crates/net` | TCP/IP e soquetes, sobre a smoltcp |
| `crates/cmd` | Linguagem do `cmd.exe` |
| `crates/desktop` | Janelas: ordem, foco, molduras e composição da tela |
| `crates/som` | Mistura do som e caminho até a saída dentro da placa |
| `crates/ondas` | Formatos de som dos programas e conversão para o da placa |
| `crates/registro` | Registro do Windows: chaves, valores e o arquivo que os guarda |
| `crates/venus` | Comandos do Vulkan para a placa da máquina virtual |
| `crates/sandbox` | O que cada programa pode alcançar no disco, e as permissões |
| `crates/abi` | Contrato entre o kernel e as camadas |
| `crates/linux` | Camada Linux |
| `crates/nt` | Camada NT, parte do kernel |
| `crates/ntabi` | Fronteira entre a nossa `ntdll` e o kernel |
| `windows` | DLLs do sistema e programas Windows de exemplo |
| `ferramentas` | Gerador da tabela do Vulkan |
| `programas` | Programas Linux de exemplo e de teste, estáticos e dinâmicos |
| `xtask` | Geração do disco e testes |

Decisões e próximos passos: [docs/arquitetura.md](docs/arquitetura.md) e, para Vulkan e
DirectX 12, [docs/graficos.md](docs/graficos.md).
