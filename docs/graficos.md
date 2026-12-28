# Vulkan e DirectX 12

Objetivo: jogos de Windows e de Linux de 64 bits rodando no Fusao com aceleração.

## Caminho escolhido

    jogo DirectX 12 → d3d12.dll (vkd3d-proton) ─┐
    jogo Vulkan ────────────────────────────────┴→ vulkan-1.dll → kernel → virtio-gpu → Vulkan do hospedeiro

- **Um só driver por baixo.** O DirectX 12 é traduzido para Vulkan, como o Proton faz no
  Linux. Assim, cada placa precisa de um driver Vulkan, e não de dois.
- **Primeiro a placa virtual.** O protocolo Venus leva os comandos do Vulkan até o
  hospedeiro. Funciona com qualquer placa que o hospedeiro já saiba usar, inclusive AMD e
  NVIDIA, e também sem placa, com o `lavapipe`.
- **Placas de verdade depois.** Trocam só a parte de baixo.

"Nativo" aqui quer dizer que o jogo roda direto no processador, sem emulação. A tradução do
DirectX 12 para Vulkan continua existindo.

## Etapas

| | Etapa | Como se confere |
|---|---|---|
| 1 | **Pronta.** Driver virtio-gpu: console na placa, contexto Venus, memória compartilhada, sombreadores e desenho feitos pelo kernel | `cargo xtask testar` e `cargo xtask testar vulkan` |
| 2 | **Pronta**, para programas Windows. Um contexto por processo, com limites, atrás da permissão de vídeo da sandbox | `cargo xtask testar vulkan`: `video.exe` desenha, e outra cópia dele tenta invadir o contexto alheio |
| 3 | `vulkan-1.dll` própria sobre o Venus, começando pelo que a etapa 1 usa | o mesmo triângulo, desenhado por um `.exe` |
| 4 | Janela e entrada: o mínimo de `user32`, troca de imagens (`VK_KHR_swapchain`) e mouse | programas de demonstração do Vulkan sem alteração |
| 5 | `d3d12.dll` do vkd3d-proton e `dxgi.dll` do DXVK, com o que faltar nas nossas DLLs | triângulo em DirectX 12, depois os testes do vkd3d-proton |
| 6 | Jogos: som, controle, rede e o que cada um pedir | um jogo gratuito simples de cada vez |
| 7 | Driver próprio para uma família de placas AMD e, depois, uma NVIDIA | computador com a placa |

Programas Linux que usam Vulkan carregam bibliotecas dinâmicas, que o Fusao ainda não
aceita. Eles dependem dessa outra frente, e por isso o caminho do Windows vem antes. O serviço
do kernel (`abi::Video`) é o mesmo para os dois; falta só a chamada na camada Linux.

## O que dá para testar sem placa de vídeo

Dá para testar se o resultado está certo. O `lavapipe` executa Vulkan 1.4 no processador e
declara o que o vkd3d-proton exige (Vulkan 1.3, um milhão de descritores,
`VK_EXT_robustness2` e `VK_KHR_push_descriptor`). O Venus transporta essas extensões. Que os
dois funcionem juntos no Fusao ainda precisa ser provado, na etapa 5.

**Não** dá para testar sem placa:

- desempenho: os quadros por segundo medidos com o `lavapipe` não dizem nada sobre jogos;
- drivers para AMD e NVIDIA, que nenhuma máquina virtual imita. Exigem a placa, ligada ao
  computador ou entregue à máquina virtual;
- defeitos que só aparecem com o driver de um fabricante.

## O que pode não funcionar

- Jogos com proteção contra trapaça que instala driver no kernel do Windows.
- Proteções que geram código durante a execução: o Fusao recusa memória gravável e
  executável ao mesmo tempo. Compiladores JIT esbarram no mesmo limite.
- Jogos de 32 bits, até existir essa camada.

## Licenças

| Projeto | Licença | Uso |
|---|---|---|
| Protocolo Venus (Mesa, virglrenderer) | MIT | base de `crates/venus`, escrita do zero |
| [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) | LGPL 2.1 | etapa 5, como DLL separada e substituível, com o código-fonte oferecido |
| [DXVK](https://github.com/doitsujin/dxvk) | zlib | etapa 5, só a `dxgi.dll`; depois pode trazer o DirectX 8 a 11 |

Nada da Microsoft é usado nem distribuído. Parte dos jogos traz DLLs da própria Microsoft
(como a `D3D12Core.dll`); elas não entram no Fusao, e o vkd3d-proton ocupa o lugar delas.

## Como a etapa 1 funciona

- `kernel/src/virtio.rs`: encontra o dispositivo e troca pedidos por uma fila.
- `kernel/src/gpu.rs`: tela, contextos e memória compartilhada.
- `crates/venus`: transforma comandos do Vulkan em bytes e confere as respostas.
- `kernel/src/vulkan.rs`: desenha o triângulo pelo próprio kernel, como conferência. A
  sequência está em `venus::Scene`, que o `video.exe` também usa.

Tudo o que vem do hospedeiro é conferido antes do uso: tamanhos, números e textos. O kernel
lê a memória compartilhada por cópia, porque o outro lado pode mudá-la a qualquer momento.
Se a placa parar de responder, deixa de ser usada, e a memória que ela ainda poderia ler não
é reaproveitada.

Limites: a tela fica no tamanho que a máquina virtual tinha ao iniciar, e cada quadro passa
pela memória do kernel antes de aparecer.

## Como a etapa 2 funciona

Um programa Windows usa `Call::Video` (`crates/ntabi`), com cinco operações: abrir, fechar,
enviar comandos, mapear memória da placa e devolvê-la. A `vulkan-1.dll` será construída sobre
elas.

- **Permissão:** conferida em um só lugar, ao abrir. Sem ela, nada é criado na placa.
- **Contexto próprio:** o kernel escolhe o contexto e os números dos recursos, que nunca se
  repetem. O hospedeiro só aceita, em cada contexto, os recursos dele.
- **Memória:** as áreas da placa aparecem direto no programa, sem cópia, e nunca aceitam
  execução. Um processo filho não as recebe. Elas só voltam à placa depois de saírem das
  tabelas de páginas, para que um programa não alcance a memória que passou a ser de outro.
- **Lugar próprio na fila:** um contexto que trava não para a tela nem os outros programas. O
  envio que não termina em 20 segundos inutiliza o contexto, e encerrar o programa interrompe
  a espera.
- **Limites:** 4 programas ao mesmo tempo; para cada um, 128 áreas, metade da janela de
  memória da placa (que é de até 1 GiB) e 64 KiB por envio.

O kernel não interpreta os comandos do Vulkan: confere tamanhos e destino, e a proteção
entre contextos é a do `virglrenderer`, no hospedeiro. Um defeito nele fica fora do alcance
do Fusao. Também não há limite para a memória que um programa reserva na placa sem mapear,
nem para o tempo de placa que ele usa.

Se um programa envia um comando inválido, o hospedeiro abandona o contexto sem avisar. O
envio seguinte só falha depois dos 20 segundos.

Os sombreadores em `crates/venus/shaders` são compilados com
`glslangValidator -V --target-env vulkan1.0 triangulo.vert -o triangulo.vert.spv` (e o mesmo
para `.frag`).
