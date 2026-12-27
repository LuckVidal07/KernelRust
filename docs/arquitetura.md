# Arquitetura

## Boot

1. O firmware UEFI abre `EFI/BOOT/BOOTX64.EFI` (o carregador).
2. O carregador lê `fusao/kernel.elf`, monta as tabelas de páginas definitivas,
   encerra o firmware e salta para o kernel com um `BootInfo`.
3. O kernel instala segmentos, exceções, memória, vídeo e interrupções, executa o
   autoteste e abre o console.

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
Cada thread tem sua pilha de kernel. O relógio troca de thread cem vezes por segundo;
o código do kernel não é interrompido por outra tarefa. Uma falha em qualquer thread
encerra o programa inteiro, e só ele. O limite é de 512 threads por programa.

As chamadas de sistema de um mesmo programa são atendidas uma por vez. Uma chamada que
precisa esperar não bloqueia dentro da camada: ela devolve `Outcome::Wait`, o kernel
suspende a thread com o programa destravado e, quando algo a acorda ou o prazo vence,
chama `Process::resume` para reavaliar.

A memória é entregue sob demanda: reservar uma área só anota a promessa, e cada página
ganha um quadro zerado no primeiro uso. Se a RAM acabar nessa hora, o programa é
encerrado. Por isso uma thread com pilha de 8 MiB custa só o que usar.

O kernel nunca usa um endereço vindo de um programa diretamente: confere as
permissões nas tabelas de páginas e acessa a memória pela janela de RAM. Por isso o
SMAP fica sempre ligado. Páginas graváveis e executáveis são recusadas, o que
impede, por enquanto, programas com compilador JIT.

As posições do programa, da pilha e da memória são sorteadas quando o processador
tem RDRAND. Sem ele, ficam fixas, e `getrandom` é recusada em vez de devolver bytes
previsíveis.

## Disco e arquivos

O driver atende controladores AHCI (SATA) e espera cada comando por consulta, cedendo
a vez aos outros programas. O sistema de arquivos é FAT32 com nomes longos, porque
Windows e Linux também o abrem e a especificação é pública.

Proteções dos dados de quem usa:

- O kernel só monta uma partição GPT do tipo "dados básicos" cujo nome seja
  exatamente `Fusao dados`. Discos sem ela são apenas lidos na identificação.
- Todo acesso passa por uma janela que não alcança setores fora dessa partição.
- O kernel não sabe formatar nem criar partições; só `xtask`, em arquivos de imagem.
- As escritas seguem uma ordem fixa. Desligar no meio de uma gravação perde essa
  gravação e pode deixar espaço ocupado à toa, mas não atinge os outros arquivos.
  O teste `power_loss_at_any_write` confere isso.

Limites: arquivos de até 4 GiB, sem permissões, donos ou atalhos. `chmod` e `chown`
são aceitas sem efeito, e `link` e `symlink` são recusadas.

## Camadas de compatibilidade

As duas ficam lado a lado sobre serviços neutros do kernel. Cada processo recebe
uma personalidade ao ser carregado, pelo cabeçalho do executável (`abi::identify`):
PE vai para NT, ELF vai para Linux.

- **Linux:** a interface estável são as chamadas de sistema, documentadas
  publicamente. A camada as implementa direto. Hoje atende memória, console, arquivos,
  tempo, identificação e threads (`clone` e `futex`). Faltam `fork`, `exec` e entrega
  de sinais.
- **NT/Win32:** a interface estável são as DLLs, não os números de chamada, que
  mudam entre versões do Windows. Temos `ntdll`, `kernel32`, `msvcrt` e
  `bcryptprimitives` próprias, em Rust, e números de chamada nossos. O kernel mapeia
  o programa e a `ntdll`; ela, já com as permissões do programa, liga as outras DLLs.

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
- Um sinal sempre encerra o programa inteiro.

### Limites da camada Windows

- Um estouro de pilha sempre encerra o programa, sem chamar os tratadores dele.
- O `catch` do Visual C++ funciona no formato `__CxxFrameHandler3`. Programas que tragam
  o próprio tratador (opção `/MT`) não dependem disso; os que usam `vcruntime140_1.dll`
  precisam de `__CxxFrameHandler4`, que ainda não existe.
- Os sinais do C (`signal`) só chegam por `raise` e `abort`.
- Sem janelas.
- Eventos, mutexes e semáforos funcionam só dentro do programa que os criou: nomes são
  aceitos e ignorados.
- `SuspendThread` e temporizadores de espera sempre falham, e `TerminateThread` só encerra
  a própria thread.
- `longjmp` restaura os registradores, sem executar blocos `__finally` no caminho.
- Abrir um arquivo sem compartilhá-lo não impede outro programa de abri-lo.
- Dos atributos de arquivo, só existem "pasta" e "arquivo".
- A única página de código é UTF-8.
- Memória gravável e executável ao mesmo tempo é recusada.
- Programas que fazem chamadas de sistema diretas, sem passar pela `ntdll`, não rodam.
- O sistema se apresenta como Windows 10 (10.0.19045).

## Suposições a confirmar

- O nome "Fusao" veio do nome do projeto.
- Só x86_64 com UEFI. PCs que só têm BIOS antigo não iniciam.
- O sistema se apresenta aos programas Windows como Windows 10, porque ferramentas
  atuais recusam versões antigas.
- Programas de 64 bits vêm primeiro, porque o alvo são os programas atuais. Os de 32
  bits, comuns na época do Windows XP, ficam para depois.
- `/` e `C:\` são o mesmo volume, em vez de um disco para cada sistema.
- As dependências externas em Rust são `uefi` (carregador), `spleen-font` (fonte
  da tela) e `fatfs` e `gpt` (só na geração do disco).

## Limites atuais

Um só núcleo, teclado PS/2 em disposição americana, sem rede, USB ou discos
NVMe e IDE. Os horários dos arquivos são gravados em UTC. O vídeo é o que o firmware entrega, sem aceleração.
O relógio tem resolução de 10 ms. O console tem eco sempre ligado, então
programas que controlam o próprio eco mostram o texto duas vezes.

## Próximos passos sugeridos

A ordem segue o alvo: programas atuais de Windows e Linux, de 64 bits.

1. Sinais, `fork`, `exec` e programas dinâmicos no Linux.
2. Bibliotecas do Visual C++ (`ucrtbase` e `vcruntime140`), que a maior parte dos
   programas atuais do Windows usa.
3. Janelas e desenho (`user32` e `gdi32`), com mouse.
4. Rede.
5. PCI e vídeo. AMD e NVIDIA exigem um driver por família de placa, e as placas
   recentes também dependem de firmware assinado pelo fabricante.
6. Programas de 32 bits.
