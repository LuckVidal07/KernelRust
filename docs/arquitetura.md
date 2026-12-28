# Arquitetura

## Boot

1. O firmware UEFI abre `EFI/BOOT/BOOTX64.EFI` (o carregador).
2. O carregador lê `fusao/kernel.elf`, monta as tabelas de páginas definitivas,
   encerra o firmware e salta para o kernel com um `BootInfo`.
3. O kernel instala segmentos, exceções, memória, vídeo e interrupções, executa o
   autoteste e abre o console.

## Hardware

Nada depende das peças antigas do PC, que placas atuais podem trazer desligadas.

- **Interrupções:** APIC local e I/O APICs. O 8259 fica calado, e tudo o que o firmware
  deixou ligado é bloqueado.
- **Relógio:** o temporizador do APIC local, 100 vezes por segundo, acertado pelo temporizador
  do ACPI ou, na falta dele, por HPET, 8254 ou CPUID, nesta ordem. São cinco medidas e vale a
  do meio, porque o firmware pode interromper uma delas.
- **Núcleos:** todos os que a máquina anuncia, até 64. Se um não responder à chamada, o sistema
  segue com os que já tiver.
- **ACPI:** só as tabelas fixas. O AML não é executado; o estado de desligamento é procurado
  no DSDT pelo nome `_S5_`.
- **USB:** driver xHCI próprio, por consulta a cada tique, com hubs, teclados e mouses no
  protocolo de boot do HID e discos SCSI por Bulk-Only. O que é ligado ou retirado com o sistema
  funcionando é percebido. Portas atendidas só por EHCI, de PCs antigos, não funcionam.
- **Vídeo:** a memória que o firmware entrega, em modo write-combining.

## Memória virtual

A metade baixa fica inteira para os processos. O mapa da metade alta está em
`crates/base/src/layout.rs`.

## Proteções já ativas

- Nenhuma página do kernel é gravável e executável ao mesmo tempo, nem pela
  janela que mostra toda a RAM.
- A página zero e a página abaixo da pilha não existem: ponteiro nulo e estouro
  de pilha param o kernel com diagnóstico em vez de corromper memória.
- WP, NX, SMEP, SMAP e UMIP, conforme o processador oferecer.
- Quadros de memória são zerados antes de cada uso.

Ainda faltam, entre outras: endereços aleatórios (KASLR), mitigações de execução
especulativa e Secure Boot.

## Processos

Cada programa tem seu espaço de endereços, que todas as suas threads compartilham.
Cada thread tem sua pilha de kernel. O relógio de cada núcleo troca de thread cem vezes por segundo;
o código do kernel não é interrompido por outra tarefa. Uma falha em qualquer thread
encerra o programa inteiro, e só ele. O limite é de 512 threads por programa.

Programas rodam em todos os núcleos ao mesmo tempo, mas o código do kernel, em um por vez: quem
chega de um programa espera a vez, e ela acaba quando o núcleo volta a um programa, dorme ou
espera um aparelho. É a forma mais simples de estar certo, e custa pouco a programas que fazem
contas. Muitos programas presos a chamadas de sistema disputam essa vez, e aí mais núcleos não
ajudam; dividi-la fica para quando uma medida mostrar que é preciso.

Quando um programa devolve ou protege memória, os núcleos que o estão rodando recebem uma
interrupção e esquecem as traduções de endereços antes de a chamada voltar. O teste `nucleos`
confere isso. O console, os aparelhos e o relógio são do primeiro núcleo. Uma thread pode ficar só
nos núcleos que escolher (`sched_setaffinity`, `SetThreadAffinityMask`).

As chamadas de sistema de um mesmo programa são atendidas uma por vez. Uma chamada que
precisa esperar não bloqueia dentro da camada: ela devolve `Outcome::Wait`, o kernel
suspende a thread com o programa destravado e, quando algo a acorda ou o prazo vence,
chama `Process::resume` para reavaliar.

A memória é entregue sob demanda: reservar uma área só anota a promessa, e cada página
ganha um quadro zerado no primeiro uso. Se a RAM acabar nessa hora, o programa é
encerrado. Por isso uma thread com pilha de 8 MiB custa só o que usar.

Programas dividem memória por seções (`crates/abi/src/section.rs`): conjuntos de quadros que
pertencem à seção, e não a quem os mostra, e voltam ao kernel quando a última vista ou o último
descritor some. `MAP_SHARED`, `memfd_create` e `/dev/shm` no Linux e `CreateFileMapping` no
Windows usam a mesma peça. Cada arquivo mapeado tem uma só seção, que `read`, `write` e as
vistas de qualquer programa, dos dois sistemas, enxergam igual. As páginas de um arquivo são lidas
no primeiro uso, e as alteradas vão ao disco em `msync`, `fsync`, `FlushViewOfFile` ou quando
ninguém mais o mostra. Desligar antes disso as perde.

O kernel nunca usa um endereço vindo de um programa diretamente: confere as
permissões nas tabelas de páginas e acessa a memória pela janela de RAM. Por isso o
SMAP fica sempre ligado. Páginas graváveis e executáveis são recusadas, o que
impede, por enquanto, programas com compilador JIT. Duas vistas da mesma seção, uma gravável e
outra executável, são aceitas, como no Linux e no Windows: a proteção vale por vista.

Um programa pode iniciar outro, do mesmo sistema ou do outro. Os dois compartilham só o
que foi herdado de propósito: arquivos abertos, canos, memória dividida e, no Windows, objetos com nome.
Nomes de objetos e de `/dev/shm` só valem dentro da mesma sandbox.
O limite é de 128 programas ao mesmo tempo.

As posições do programa, da pilha e da memória são sorteadas quando o processador
tem RDRAND. Sem ele, ficam fixas, e `getrandom` é recusada em vez de devolver bytes
previsíveis.

## Sandbox

O modelo é o do Flatpak: nada além do próprio programa, a não ser o que quem usa liberar.
A parte que decide fica em `crates/sandbox` e não depende do kernel; `kernel/src/sandbox.rs`
a liga aos processos.

- **Quem é o programa:** a pasta dele, ou a que contém a `bin` em que ele está. Soltos na
  raiz, em `/tmp`, em `/documentos` ou nas pastas do sistema, cada um é um programa à parte.
- **Arquivos:** as camadas Linux e Windows só recebem o disco por uma `View`. Ela troca `/tmp`
  e `/users/usuario` pelas pastas do programa em `/sandbox`, e responde que não existe a
  tudo o que não foi liberado. `/sandbox` e `/sistema` não são alcançadas nem com permissão
  para o disco inteiro. `/bin`, `/usr`, `/lib`, `/lib64` e `/windows` são de todos os programas
  e nunca aceitam gravação.
- **Processos e objetos:** um programa só vê, encerra ou abre os da mesma sandbox. Nomes de
  eventos, mutexes, grupos e canos valem só dentro dela.
- **Herança:** o que um programa inicia fica na sandbox dele, com as mesmas permissões. Assim,
  chamar outro programa não dá acesso a mais nada.
- **Console:** fica fora da sandbox, junto com o `cmd.exe` do sistema quando é o console que o
  chama. Os programas que esse `cmd` inicia recebem cada um a sua. Um arquivo que ele
  redireciona (`prog > saida.txt`) chega ao programa já aberto, sem permissão para a pasta.
- **Permissões:** ficam em `/sistema/permissoes.txt`, que só o console grava, e são fixadas
  quando o programa começa. `process::allows_video` responde pela de vídeo, negada por padrão.

O autoteste roda `fuga` e `fuga.exe`, que tentam sair da sandbox por caminhos, nomes, processos,
objetos e outros programas. Limites: não há cota de disco, memória ou processador por
programa, só a de 64 processos por sandbox; o console é dividido por todos, e um programa
em segundo plano pode ler o que for digitado nele; o espaço livre do disco é visível; quem
está em uma pasta sem permissão recebe erro ao usar caminhos relativos.

## Registro do Windows

Cada programa tem o seu, em `AppData\Local\Fusao\registro.dat` da pasta do usuário, que na
sandbox é a dele. Por isso o que um programa grava não chega aos outros, e ele pode gravar até em
`HKEY_LOCAL_MACHINE`, como os instaladores fazem.

- **Formato** (`crates/registro`): um diário. Cada mudança acrescenta um registro com
  conferência ao fim do arquivo, e a árvore é refeita aplicando-os sobre as chaves que já vêm com
  o sistema (`base.rs`). Uma gravação interrompida perde só a última mudança. Quando passa de
  1 MiB e de quatro vezes o que guarda, o arquivo é refeito e trocado de uma vez.
- **Funções** (`windows/outras/src/registry.rs`): as `Reg*` da `advapi32`. Um mutex com nome põe
  em fila os processos da mesma sandbox, e cada um lê só o que os outros acrescentaram.

Datas, números e idioma saem no formato do Brasil (`windows/kernel32/src/regional.rs`), ou no dos
Estados Unidos para quem o pede. Esse formato é fixo: mudar `Control Panel\International` não o
altera.

## Disco e arquivos

Há drivers para controladores AHCI (SATA) e NVMe e para discos USB. Eles mandam um comando por
vez e esperam por consulta, cedendo a vez aos outros programas. Um controlador que não responde
em 30 segundos é reiniciado, e o programa recebe um erro. Ao desligar o computador, o disco NVMe
é avisado antes. O sistema de arquivos é FAT32 com nomes longos, porque
Windows e Linux também o abrem e a especificação é pública.

Proteções dos dados de quem usa:

- O kernel só monta uma partição GPT do tipo "dados básicos" cujo nome seja
  exatamente `Fusao dados`, e só no disco de onde iniciou. O carregador informa o GUID da
  partição de boot, e o disco precisa ter essa partição.
- Iniciado por USB, o kernel nem liga os controladores dos discos internos.
- Com duas cópias idênticas ligadas ao mesmo tempo, não há como saber qual é a certa: o
  kernel não monta nenhuma.
- Todo acesso passa por uma janela que não alcança setores fora dessa partição.
- O kernel não sabe formatar nem criar partições; só `xtask`, em arquivos de imagem.
- As escritas seguem uma ordem fixa. Desligar no meio de uma gravação perde essa
  gravação e pode deixar espaço ocupado à toa, mas não atinge os outros arquivos.
  O teste `power_loss_at_any_write` confere isso.

Limites: arquivos de até 4 GiB, sem permissões, donos ou atalhos. `chmod` e `chown`
são aceitas sem efeito, e `link` e `symlink` são recusadas, menos `link` em `/dev/shm`.

## Vídeo

O console começa no vídeo do firmware. Se houver uma placa virtio-gpu, passa para ela: a
tela vira uma área da memória do kernel, e o relógio envia ao hospedeiro só as linhas que
mudaram. Com um hospedeiro que ofereça Vulkan, cada programa com permissão de vídeo
pode ter um contexto próprio nele.

A barra de tarefas, o menu e as perguntas do sistema são desenhados pelo próprio kernel
(`crates/desktop/src/bar.rs`, com as ações em `kernel/src/area.rs`): nenhum programa os vê, os cobre
ou clica neles. Um aviso só aceita cliques um segundo depois de aparecer, para não receber o que era
para a janela de baixo. A exceção é uma janela sem moldura do tamanho da tela, como a de um jogo,
que cobre a barra enquanto tem o teclado.

O gerenciador de arquivos (`gerente.exe`) é um programa comum, mas uma ferramenta do sistema, como o
`cmd.exe`: roda fora de sandbox. O que ele abre, por `ShellExecuteW`, passa pelo kernel e começa na
sandbox do próprio programa. Escolher um arquivo vale como permissão para o editor mudar só aquele
arquivo, só daquela vez.

Enquanto há janelas, a tela é montada em memória comum, com o console no fundo, e só o que
mudou vai ao vídeo, qualquer que seja ele. Ver [graficos.md](graficos.md).

O mouse PS/2 e os USB, assim como os teclados, entregam o que acontece em `arch/input.rs`. De lá,
as teclas vão ao console ou às janelas.

## Som

O driver (`kernel/src/hda.rs`) segue a especificação Intel High Definition Audio 1.0a, que as
placas-mãe atuais usam. Ele pergunta ao chip de som que saídas existem e acha, com `crates/som`, o caminho
até cada uma das analógicas; caixas e fones tocam o mesmo. A placa lê um círculo de
memória em 48 kHz, estéreo, 16 bits.

O kernel mistura todos os programas (`crates/som/src/mixer.rs`). Cada um tem filas próprias, só as
suas, e a cada aviso do relógio o kernel deixa prontos os próximos 40 ms. O que já tocou é apagado do
círculo: se o kernel atrasar, há silêncio, não repetição. O volume geral, que é do sistema e não dos
programas, fica em `/sistema/volume.txt`.

Do lado Windows (`windows/outras/src`), a WASAPI e a `winmm` convertem o formato do programa para o
da placa, com os filtros de `crates/ondas`, e enviam pela chamada `Sound`. O DirectSound e o
XAudio2 são os do Wine, que tocam pela WASAPI. O teste automático grava o que a máquina virtual
toca e confere as notas.

## Rede

- O TCP/IP é o da biblioteca `smoltcp`; `crates/net` faz dela soquetes com o comportamento que
  os programas esperam, e roda fora do kernel nos testes, com perda e atraso de pacotes e com
  sequências aleatórias de chamadas.
- `kernel/src/realtek.rs` atende RTL8168/8111 e RTL8139C+, sem interrupções: a placa é
  consultada a cada tique, depois das chamadas de rede e sem parar enquanto há conversa.
- O endereço vem por DHCP. Os nomes são resolvidos pelo servidor que ele indicar; o kernel
  escreve `/etc/resolv.conf` para os programas Linux, que perguntam sozinhos.
- Cada sandbox tem a própria interface interna (127.0.0.1 e ::1). Só com `usar rede` um
  programa passa à interface comum, que inclui o cabo. Assim, um programa sem permissão não
  alcança nem os servidores locais dos outros.
- No Windows, a nossa `ws2_32` pede tudo por `NtDeviceIoControlFile`, com códigos próprios. Só
  o de espera (`AFD_POLL`) é o do Windows, porque programas em Rust e Node.js o usam direto.
- Portas escolhidas pelo sistema avançam aos poucos, para não repetir logo uma que o outro
  lado ainda guarda.

Limites:

- Só placas Realtek por cabo. A RTL8168 nunca foi testada: as máquinas virtuais não a têm.
- Não há `AF_UNIX` no Windows, soquetes crus, `netlink`, `SO_REUSEPORT` nem tempos de
  `SO_KEEPALIVE`.
- No Windows, faltam `TransmitFile`, `WSARecvMsg`, `WSASendMsg`, `WSAEnumProtocols` e `AcceptEx`
  com dados iniciais. Endereço não vira nome (`getnameinfo` devolve o número).
- `crypt32` só entrega a lista de autoridades. Conferir uma cadeia de certificados por ela
  falha sempre, e não há `schannel`: servem os programas que trazem a própria biblioteca TLS.

## Camadas de compatibilidade

As duas ficam lado a lado sobre serviços neutros do kernel. Cada processo recebe
uma personalidade ao ser carregado, pelo cabeçalho do executável (`abi::identify`):
PE vai para NT, ELF vai para Linux.

- **Linux:** a interface estável são as chamadas de sistema, documentadas
  publicamente. A camada as implementa direto. Hoje atende memória, console, arquivos,
  tempo, identificação, threads (`clone` e `futex`), processos (`fork`, `vfork`,
  `execve`, `wait4`), canos, sinais, `epoll`, `eventfd`, `timerfd`, soquetes locais e
  travas de arquivo.
- **NT/Win32:** a interface estável são as DLLs, não os números de chamada, que
  mudam entre versões do Windows. As DLLs são próprias, em Rust, com números de chamada
  nossos. O kernel mapeia o programa e a `ntdll`; ela, já com as permissões do programa,
  liga as outras DLLs.

### Programas dinâmicos do Linux

Um ELF dinâmico traz o nome de um carregador (`/lib64/ld-linux-x86-64.so.2`). O kernel mapeia
os dois, cada um em um endereço sorteado, e começa pelo carregador, que recebe pelo vetor
auxiliar onde está o programa. Achar e ligar as bibliotecas é trabalho dele, já com as
permissões do programa e pela mesma `View` da sandbox. Se o carregador não estiver no
disco, o programa é recusado com o nome do que falta.

As bibliotecas são as do Ubuntu, sem alteração, em vez de versões próprias como no Windows:
são software livre, e a interface estável do Linux está nas chamadas de sistema, que são
nossas. `/bin/x` é procurado também em `/usr/bin/x`, porque o FAT32 não tem o atalho que as
distribuições usam.

### DLLs do sistema

Um mesmo arquivo atende vários nomes, porque no Windows eles também são fachadas:

| Arquivo | Nomes que atende |
|---|---|
| `ntdll` | `ntdll` |
| `kernel32` | `kernel32`, `kernelbase`, `api-ms-win-*`, `ext-ms-win-*`, `shlwapi` |
| `msvcrt` | `msvcrt`, `ucrtbase`, `api-ms-win-crt-*`, `vcruntime140*`, `msvcp140*` (parte) |
| `ws2_32` | `ws2_32` |
| `vulkan` | `vulkan-1` |
| `janelas` | `user32`, `gdi32`, `comdlg32`, `winspool.drv`, `msimg32`, `shcore`, `dwmapi`, `uxtheme` e `opengl32` (só o que diz que não há) |
| `outras` | `advapi32`, `bcrypt`, `bcryptprimitives`, `combase`, `imm32`, `ole32`, `oleaut32`, `powrprof`, `propsys`, `rpcrt4`, `setupapi`, `shell32`, `userenv`, `version`, `winmm`, `avrt` |

Uma DLL é procurada, nesta ordem: entre as do sistema, na pasta de quem a pediu, na pasta
do programa e nas pastas somadas com `AddDllDirectory` ou `SetDllDirectory`. Nenhuma DLL
da Microsoft é usada nem distribuída. A `comctl32` é a do Wine, um arquivo comum do disco.

Uma função ausente não impede o programa de abrir. Se for chamada, o sistema escreve o
nome dela e encerra o programa. Um pedido que ainda não pode
ser atendido devolve um erro do Windows. As poucas exceções, aceitas sem efeito porque
programas comuns param sem elas, estão nos limites abaixo.

### Programas que iniciam outros

- **Linux:** `fork` copia na hora toda a memória usada pelo programa; `vfork` e
  `posix_spawn` compartilham a memória até o `execve`, como no Linux. Roteiros com `#!`
  chamam o interpretador indicado.
- **Windows:** o kernel monta o processo novo de uma vez, com os handles herdáveis ou só os
  da lista pedida. `.bat` e `.cmd` passam pelo `cmd.exe`, que é próprio e está em
  `C:\Windows\System32`. Operações em segundo plano (`OVERLAPPED`) funcionam em canos,
  com eventos, rotinas de conclusão ou portas de conclusão.
- **Entre os dois:** um programa Linux chama um `.exe` pelo caminho, e um programa Windows
  chama um programa Linux do mesmo jeito. Sem caminho, `ola` é primeiro `ola.exe`, como
  no Windows; `C:\bin\ola` é o de Linux. Passam a entrada, a saída, a saída de erros, as
  variáveis de ambiente, a pasta atual e o código de saída.

Os programas do disco de boot aparecem em `/bin` (Linux) e `/windows/system32` (Windows)
quando são chamados pelo nome, mas não na listagem dessas pastas.

### Soquetes locais no Linux

Um soquete `AF_UNIX` (`abi::local`) é um par de filas iguais às dos canos, em fluxo, por
mensagens ou por mensagens soltas. Quem escuta guarda as ligações que ainda não aceitou, e uma
ligação já pode enviar antes disso, como no Linux.

- **Nomes:** `bind` com um caminho cria um arquivo vazio, com as permissões de gravação da
  sandbox, e o nome vale enquanto esse arquivo existir. Nomes abstratos não tocam o disco. Os dois
  só são encontrados por programas da mesma sandbox: um programa não alcança os soquetes de outro
  que você não ligou a ele.
- **Arquivos abertos** (`SCM_RIGHTS`) viajam presos ao trecho enviado, e quem recebe ganha um
  descritor do mesmo arquivo, com o acesso que ele já tinha. Até 1024 por sandbox podem estar a
  caminho. Os que sobram em soquetes que ninguém mais alcança são fechados quando o último
  programa da sandbox termina.
- **Identidade** (`SO_PEERCRED`, `SO_PASSCRED`): o número do programa é o verdadeiro, e um
  programa não consegue se passar por outro.

### Exceções no Windows

Quando um programa Windows causa uma falha, o kernel guarda os registradores dele na
própria pilha e desvia a thread para a `ntdll`. O resto acontece dentro do programa, com
as permissões dele: a `ntdll` consulta os tratadores globais, percorre a pilha com as
tabelas `.pdata` de cada imagem e, por fim, chama o filtro do programa. Ao voltar, o
kernel recusa endereços fora da área do programa e ignora os bits de estado que um
programa não pode mudar.

O caminho serve para `__try`, para C++ do MinGW e do Clang e para `panic` do Rust. As
exceções lançadas pelo próprio programa seguem a mesma busca, sem passar pelo kernel.

### Limites da camada Linux

- `clone` só cria threads. `futex` atende esperar, acordar e transferir; mutexes com
  herança de prioridade ou "robustos" não são atendidos.
- Os sinais que param um programa (`SIGSTOP`, `SIGTSTP`) são ignorados.
- A máscara de sinais de `ppoll`, `pselect` e `epoll_pwait` é ignorada.
- Tocar uma página depois do fim de um arquivo mapeado encerra o programa com `SIGSEGV`, e não
  `SIGBUS`. Uma vista privada deixa de ver mudanças do arquivo depois da primeira leitura.
- `/dev/shm` não pode ser listada nem ter pastas, e o conteúdo some quando o último programa da
  sandbox termina. `memfd_create` não aceita selos.
- Soquetes locais: não há dados urgentes (`MSG_OOB`), e um nome abstrato só fica livre quando o
  soquete é fechado de fato. Depois de uma queda de energia, o arquivo vazio de um nome continua no
  disco e precisa ser apagado, como no Linux; nas listagens feitas depois de reiniciar, ele aparece
  como arquivo comum.
- As travas de `fcntl` são soltas no `execve`, e `F_SETLKW` não detecta impasses.
- `inotify`, `signalfd`, `timer_create`, `mremap`, `statx`, `io_uring` e
  `clone3` respondem que não existem; os programas testados usam a alternativa.
- Compiladores JIT, como o do Node.js, param por causa da recusa a páginas graváveis e
  executáveis.
- Um programa pode ter até 256 MiB no disco.
- Os tempos de processador em `wait4`, `times` e `getrusage` não são medidos.

### Limites da camada Windows

- Um estouro de pilha sempre encerra o programa, sem chamar os tratadores dele.
- A `msvcp140` completa, com `iostream` e `locale`, é a do Wine. Num disco sem ela, sobra a
  parte própria: exceções padrão, `exception_ptr`, mutexes, variáveis de condição e threads.
- O COM só tem quatro tipos de objeto: a memória (`IMalloc`), os aparelhos de som, o DirectSound
  e o XAudio2 2.7. Os dois últimos vêm das DLLs do Wine.
- Só há um console: pedir outro (`CREATE_NEW_CONSOLE`, `CREATE_NO_WINDOW`) é aceito, mas o
  programa novo usa o mesmo. A função dada a `SetConsoleCtrlHandler` nunca é chamada:
  Ctrl+C encerra os programas Windows, também os que estão em segundo plano.
- Dos limites de um grupo de processos (`JobObject`), valem encerrar todos ao fechar e
  deixar sair do grupo. Os outros são recusados.
- `CreateFileMapping` recusa `SEC_IMAGE` e páginas grandes. Uma seção com `SEC_RESERVE` já nasce
  comprometida. Vistas em outro processo são recusadas.
- `SetWaitableTimer` com rotina de conclusão é recusada.
- Os descritores do C acima de 2 não passam ao programa iniciado; os handles passam.
- O `cmd.exe` não tem `start` com janela, associações de arquivos nem `more`.
- `LockFile` é aceita, mas não trava nada: dois programas podem gravar o mesmo trecho.
- O registro não avisa os programas de mudanças, não tem permissões por chave, e as chaves
  temporárias (`REG_OPTION_VOLATILE`) também ficam no disco.
- Só há a localidade "C", com UTF-8, e o fuso UTC.
- `*` e `?` na linha de comando chegam ao programa sem expansão.
- Permissões pedidas ao criar um arquivo ou pasta são conferidas, mas não guardadas,
  porque o FAT32 não as tem. `_chmod` para só leitura é recusada.
- `_set_se_translator` não existe.
- O valor FLS de uma fibra parada não é limpo quando a posição é liberada.
- Os sinais do C (`signal`) só chegam por `raise` e `abort`.
- Das janelas falta bastante: ver a lista em [graficos.md](graficos.md).
- Do som falta gravar (microfone), MIDI, o uso exclusivo da placa e tocar arquivos por `mciSendString`.
  O volume de cada programa vale para ele, mas não aparece em lugar nenhum.
- `SuspendThread` sempre falha, e `TerminateThread` só encerra a própria thread.
- `longjmp` restaura os registradores, sem executar blocos `__finally` nem destrutores
  no caminho.
- Abrir um arquivo sem compartilhá-lo não impede outro programa de abri-lo.
- Dos atributos de arquivo, só existem "pasta" e "arquivo".
- A única página de código é UTF-8.
- Memória gravável e executável ao mesmo tempo é recusada.
- Programas que fazem chamadas de sistema diretas, sem passar pela `ntdll`, não rodam.
- O sistema se apresenta como Windows 10 (10.0.19045).

## Suposições a confirmar

- Na sandbox, a pasta de um programa é só de leitura para ele e a permissão vale para a
  pasta inteira, não para cada executável.
- O teclado começa como Estados Unidos (Internacional), o de quem pediu o projeto.
- O nome "Fusao" veio do nome do projeto.
- Só x86_64 com UEFI. PCs que só têm BIOS antigo não iniciam.
- O sistema se apresenta aos programas Windows como Windows 10, porque ferramentas
  atuais recusam versões antigas.
- Programas de 64 bits vêm primeiro, porque o alvo são os programas atuais. Os de 32
  bits, comuns na época do Windows XP, ficam para depois.
- `/` e `C:\` são o mesmo volume, em vez de um disco para cada sistema.
- As bibliotecas do Linux são as do Ubuntu 26.04, a versão de suporte longo mais nova. Um
  programa feito para uma glibc mais nova que a 2.43 não abre.
- As dependências externas em Rust são `uefi` (carregador), `spleen-font` (fonte
  da tela), `libm` (contas da biblioteca C), `smoltcp` (TCP/IP) e, só na geração do disco, `fatfs`, `gpt`, `tar`,
  `ruzstd` e `sha2`.

## Limites atuais

Sem discos IDE. O kernel roda em um núcleo por vez e só rodou com vários em máquinas virtuais. Discos USB e NVMe só com setores de 512 bytes. O driver NVMe só
rodou em máquinas virtuais.
O driver xHCI usa cadastros de 64 bytes quando o controlador pede, como fazem muitos PCs, mas
as máquinas virtuais de teste só têm os de 32: essa parte ainda não foi exercitada.
Os horários dos arquivos são gravados em UTC. O vídeo é o do firmware ou o de uma placa
virtio-gpu. Só nela os programas têm aceleração.
Os programas leem o relógio com precisão de microssegundos, mas uma espera só termina em um dos avisos
do relógio, a cada 10 ms.
Só os programas Windows têm som, e só pelas saídas analógicas da placa-mãe: nada sai pelo HDMI ou
DisplayPort da placa de vídeo. O driver só rodou na placa da máquina virtual.

## Próximos passos sugeridos

A ordem segue o alvo: programas atuais de Windows e Linux, de 64 bits.

1. Permissão para programas que geram código enquanto rodam (JIT), como o Node.js.
2. Som em programas Linux, e pelo HDMI ou DisplayPort.
3. Objetos COM.
4. DirectX 12 e drivers de vídeo, na ordem de [graficos.md](graficos.md). AMD e
   NVIDIA exigem um driver por família de placa, e as placas recentes também dependem de
   firmware assinado pelo fabricante.
5. Programas de 32 bits.
