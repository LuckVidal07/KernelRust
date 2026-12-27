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

## Camadas de compatibilidade

As duas ficam lado a lado sobre serviços neutros do kernel. Cada processo recebe
uma personalidade ao ser carregado, pelo cabeçalho do executável (`abi::identify`):
PE vai para NT, ELF vai para Linux.

- **Linux:** a interface estável são as chamadas de sistema, documentadas
  publicamente. A camada as implementa direto.
- **NT/Win32:** a interface estável são as DLLs, não os números de chamada, que
  mudam entre versões do Windows. O plano é ter `ntdll`, `kernel32` etc. próprias
  e escolher nossos números. O Wine (LGPL) serve de referência de comportamento.

## Suposições a confirmar

- O nome "Fusao" veio do nome do projeto.
- Só x86_64 com UEFI. PCs que só têm BIOS antigo não iniciam.
- Programas de 32 bits ficam para depois. Isso pesa para o Windows XP, cujos
  programas são quase todos de 32 bits.
- As dependências externas em Rust são `uefi` (carregador), `spleen-font` (fonte
  da tela) e `fatfs` e `gpt` (só na geração do disco).

## Limites atuais

Um só núcleo, teclado PS/2 em disposição americana, sem disco, rede, USB, modo
usuário ou processos. O vídeo é o que o firmware entrega, sem aceleração.

## Próximos passos sugeridos

1. Modo usuário, processos e escalonador.
2. Primeiro programa Linux estático (`write` e `exit`).
3. Primeiro programa Windows de console, com `ntdll` e `kernel32` próprias.
4. Sistema de arquivos e disco.
5. PCI e vídeo. AMD e NVIDIA exigem um driver por família de placa, e as placas
   recentes também dependem de firmware assinado pelo fabricante.
