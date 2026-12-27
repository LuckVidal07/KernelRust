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

Cada programa tem seu espaço de endereços e sua pilha de kernel. O relógio troca de
programa cem vezes por segundo; o código do kernel não é interrompido por outra
tarefa. Uma falha encerra só o programa que a causou.

O kernel nunca usa um endereço vindo de um programa diretamente: confere as
permissões nas tabelas de páginas e acessa a memória pela janela de RAM. Por isso o
SMAP fica sempre ligado. Páginas graváveis e executáveis são recusadas, o que
impede, por enquanto, programas com compilador JIT.

As posições do programa, da pilha e da memória são sorteadas quando o processador
tem RDRAND. Sem ele, ficam fixas, e `getrandom` é recusada em vez de devolver bytes
previsíveis.

## Camadas de compatibilidade

As duas ficam lado a lado sobre serviços neutros do kernel. Cada processo recebe
uma personalidade ao ser carregado, pelo cabeçalho do executável (`abi::identify`):
PE vai para NT, ELF vai para Linux.

- **Linux:** a interface estável são as chamadas de sistema, documentadas
  publicamente. A camada as implementa direto. Hoje atende memória, console, tempo
  e identificação. Faltam arquivos, `fork`, `exec`, threads e entrega de sinais.
- **NT/Win32:** a interface estável são as DLLs, não os números de chamada, que
  mudam entre versões do Windows. Temos `ntdll`, `kernel32`, `msvcrt` e
  `bcryptprimitives` próprias, em Rust, e números de chamada nossos. O kernel mapeia
  o programa e a `ntdll`; ela, já com as permissões do programa, liga as outras DLLs.

### Limites da camada Windows

- Exceções não são entregues ao programa: uma falha o encerra com o código que o
  Windows usaria. C++ sem exceções funciona; `throw` e `__try` não.
- Uma thread por processo, sem arquivos nem janelas.
- A única página de código é UTF-8.
- Memória gravável e executável ao mesmo tempo é recusada.
- Programas que fazem chamadas de sistema diretas, sem passar pela `ntdll`, não rodam.
- O sistema se apresenta como Windows 10 (10.0.19045).

## Suposições a confirmar

- O nome "Fusao" veio do nome do projeto.
- Só x86_64 com UEFI. PCs que só têm BIOS antigo não iniciam.
- O sistema se apresenta aos programas Windows como Windows 10, porque ferramentas
  atuais recusam versões antigas.
- Programas de 32 bits ficam para depois. Isso pesa para o Windows XP, cujos
  programas são quase todos de 32 bits.
- As dependências externas em Rust são `uefi` (carregador), `spleen-font` (fonte
  da tela) e `fatfs` e `gpt` (só na geração do disco).

## Limites atuais

Um só núcleo, teclado PS/2 em disposição americana, sem disco (os programas são
lidos no boot), rede ou USB. O vídeo é o que o firmware entrega, sem aceleração.
O relógio tem resolução de 10 ms. O console tem eco sempre ligado, então
programas que controlam o próprio eco mostram o texto duas vezes.

## Próximos passos sugeridos

1. Sistema de arquivos e disco, comuns às duas camadas.
2. Threads nas duas camadas, `fork` e `exec` no Linux.
3. Exceções estruturadas no Windows e sinais no Linux.
4. Programas de 32 bits, necessários para a maior parte dos programas do Windows XP.
5. PCI e vídeo. AMD e NVIDIA exigem um driver por família de placa, e as placas
   recentes também dependem de firmware assinado pelo fabricante.
