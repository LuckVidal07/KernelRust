# Vulkan e DirectX 12

Objetivo: jogos de Windows e de Linux de 64 bits rodando no Fusao com aceleração.

## Caminho escolhido

    jogo DirectX 12 → d3d12.dll (Wine) ─────────┐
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
| 3 | **Pronta**, sem janelas. `vulkan-1.dll` própria sobre o Venus, até o Vulkan 1.4 | `cargo xtask testar vulkan`: `triangulo.exe` desenha e faz contas só pela interface normal do Vulkan |
| 4 | **Pronta.** Janelas, mouse, `user32`, `gdi32` e `VK_KHR_swapchain` | `cargo xtask testar`: `janela.exe`, com cliques e teclas; `cargo xtask testar vulkan`: `triangulo.exe janela` |
| 5 | **Pronta.** O que os programas comuns pedem: fontes, menus, listas, ícones, abrir e salvar arquivo, `comctl32` | `cargo xtask testar`: `controles.exe` |
| 6 | **Começou.** `d3d12.dll` e `dxgi.dll` do Wine sobre a nossa `vulkan-1.dll`. Desenha fora da tela e em janela; falta exercitar o resto da interface | `cargo xtask testar vulkan`: `directx.exe` e `directx.exe janela` |
| 7 | **Pronta.** Área de trabalho: barra de tarefas, menu, gerenciador de arquivos e perguntas de permissão | `cargo xtask testar`: o teste usa a barra, o menu e o gerenciador pelo teclado e pelo mouse |
| 8 | **Em parte.** Jogos: o som está pronto; falta controle e o que cada um pedir | um jogo gratuito simples de cada vez |
| 8 | Driver próprio para uma família de placas AMD e, depois, uma NVIDIA | computador com a placa |

Programas Linux que usam Vulkan carregam bibliotecas dinâmicas, que o Fusao ainda não
aceita. Eles dependem dessa outra frente, e por isso o caminho do Windows vem antes. O serviço
do kernel (`abi::Video`) é o mesmo para os dois; falta só a chamada na camada Linux.

## O que dá para testar sem placa de vídeo

Dá para testar se o resultado está certo. O `lavapipe` executa Vulkan 1.4 no processador e
declara também o que o vkd3d-proton exige (Vulkan 1.3, um milhão de descritores,
`VK_EXT_robustness2` e `VK_KHR_push_descriptor`), e o Venus transporta essas extensões. Que ele
funcione no Fusao ainda precisa ser provado.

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
| Protocolo Venus (Mesa, virglrenderer) | MIT | base de `crates/venus`; a tabela de comandos é gerada a partir dele, com o aviso em `crates/venus/LICENCA-VENUS.txt` |
| [Registro do Vulkan](https://github.com/KhronosGroup/Vulkan-Docs) (Khronos) | Apache 2.0 ou MIT | nomes alternativos das funções, na `vulkan-1.dll` |
| [ash](https://github.com/ash-rs/ash) | MIT ou Apache 2.0 | no programa de teste `triangulo.exe` e, só as definições de estruturas, na `vulkan-1.dll` |
| [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) | LGPL 2.1 | não usado; candidato a substituir as DLLs do Wine nos jogos, como arquivo separado |
| [Wine](https://www.winehq.org) e vkd3d | LGPL 2.1 ou posterior | DirectX 12, `dxgi` e controles, em DLLs separadas; duas são compiladas à parte; ver [terceiros.md](terceiros.md) |
| [DXVK](https://github.com/doitsujin/dxvk) | zlib | não usado; candidato para o DirectX 8 a 11 |

Nada da Microsoft é usado nem distribuído. Parte dos jogos traz DLLs da própria Microsoft
(como a `D3D12Core.dll`); elas não entram no Fusao, e as do Wine ocupam o lugar delas.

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
enviar comandos, mapear memória da placa e devolvê-la. A `vulkan-1.dll` é construída sobre elas.

- **Permissão:** conferida em um só lugar, ao abrir. Sem ela, nada é criado na placa.
- **Contexto próprio:** o kernel escolhe o contexto e os números dos recursos, que nunca se
  repetem. O hospedeiro só aceita, em cada contexto, os recursos dele.
- **Memória:** as áreas da placa aparecem direto no programa, sem cópia, e nunca aceitam
  execução. Um processo filho não as recebe. Elas só voltam à placa depois de saírem das
  tabelas de páginas, para que um programa não alcance a memória que passou a ser de outro.
- **Lugar próprio na fila:** um contexto que trava não para a tela nem os outros programas. O
  envio que não termina em 20 segundos inutiliza o contexto, e encerrar o programa interrompe
  a espera.
- **Limites:** 4 programas ao mesmo tempo; para cada um, 1024 áreas, metade da janela de
  memória da placa (que é de até 1 GiB) e 64 KiB por envio.

O kernel não interpreta os comandos do Vulkan: confere tamanhos e destino, e a proteção
entre contextos é a do `virglrenderer`, no hospedeiro. Um defeito nele fica fora do alcance
do Fusao. Também não há limite para a memória que um programa reserva na placa sem mapear,
nem para o tempo de placa que ele usa.

Se um programa envia um comando inválido, o hospedeiro abandona o contexto sem avisar. O
envio seguinte só falha depois dos 20 segundos.

## Como a etapa 3 funciona

O Vulkan tem centenas de funções, mas todas têm as mesmas poucas formas. Por isso quase nada
foi escrito função por função:

- `ferramentas/gerar_vulkan.py` lê o protocolo Venus e gera `crates/venus/src/table.rs`, com a
  posição de cada campo de 471 estruturas e 293 comandos, e `windows/vulkan/src/commands.rs`,
  com as funções da DLL. Os dois arquivos ficam no repositório: compilar o Fusao não exige o
  gerador.
- `crates/venus/src/codec.rs` percorre a tabela para escrever um pedido e ler a resposta.
- `windows/vulkan` faz à mão o que o protocolo não transporta: filas, memória mapeada, esperas,
  gravação de comandos, modelos de descritores e a lista de placas e extensões.

Para gerar de novo, é preciso Python, um compilador C, a pasta `src/venus/venus-protocol` do
`virglrenderer` e o `vk.xml` do Khronos:

    python3 ferramentas/gerar_vulkan.py PASTA_VENUS_PROTOCOL VK_XML

Comandos sem resposta se acumulam e seguem junto com o próximo que peça uma. Os de desenho ficam
no programa até o fim da gravação. O que passa de 64 KiB vai por memória compartilhada.

O Vulkan manda ignorar certos campos conforme outros, e um programa pode deixar lixo neles. O
hospedeiro encerra a conversa diante de um identificador que não conhece, então a tabela diz
quando esses campos valem, e os outros seguem zerados.

O que falta ou limita:

- Traçado de raios, cópia direta entre imagens e a memória do programa (`hostImageCopy`) e troca
  de memória com outros programas não são oferecidos.
- Não há camadas de validação. Uma chamada errada do programa pode encerrar a conversa com o
  hospedeiro, e as seguintes devolvem `VK_ERROR_DEVICE_LOST`.
- Esperar pela placa ocupa o processador, porque o programa pergunta sem parar se ela terminou.
- A memória que a placa e o programa enxergam ao mesmo tempo é pouca: metade da janela da
  máquina virtual, ou 512 MiB com as opções do `cargo xtask`. Jogos grandes vão exigir mais.

Além do `triangulo.exe`, a [wgpu](https://github.com/gfx-rs/wgpu) 31.0.1, biblioteca gráfica usada
pelo Firefox, funcionou sem alteração. Um programa pequeno feito com ela desenhou 100 quadros com
textura e profundidade, e a última imagem saiu idêntica à do mesmo programa no Linux, com o mesmo
`lavapipe`. Com a leitura de cada quadro, foram 147 por segundo no Fusao e 794 no Linux, direto no
hospedeiro. Esse teste foi feito uma vez, à mão, e não faz parte do `cargo xtask testar`.

## Como a etapa 4 funciona

O kernel conhece só as janelas principais. Guarda os pontos do conteúdo de cada uma, desenha a
moldura, o ponteiro e o console atrás de tudo, e entrega teclas, cliques, foco e tamanho a quem
é dono da janela. A tela é montada em memória comum, e por isso **funciona também no vídeo do
firmware**, sem placa virtual nem aceleração.

- `crates/desktop`: ordem, foco, molduras, arrasto e composição, testáveis fora do kernel.
- `kernel/src/windows.rs`: liga isso à tela, ao teclado e ao mouse. Quem monta a tela é a tarefa
  do console, no máximo uma vez a cada 10 ms.
- `Call::Window` (`crates/ntabi`): o que os programas podem pedir. Não exige permissão, mas uma
  janela só pode tomar o foco do console ou de outra do mesmo programa, e nenhum programa vê
  as janelas, as teclas ou a tela dos outros. Alt+Tab e Alt+F4 são do kernel.
- `windows/janelas`: `user32`, `gdi32`, `msimg32`, `shcore` e `dwmapi`. Classes, filas de mensagens,
  janelas filhas, controles, diálogos e desenho ficam no próprio programa.

No Vulkan, as imagens de uma janela são imagens comuns do hospedeiro, que não fica sabendo dela.
`vkQueuePresentKHR` copia a imagem para memória visível, espera a cópia e entrega os pontos ao
kernel. Isso é simples e correto, mas custa: cada quadro passa pelo processador, e o programa
não prepara o seguinte enquanto a placa trabalha.

Programas de terceiros testados à mão, com as DLLs oficiais e sem alteração: o exemplo
`triangle-vulkan` do [GLFW](https://www.glfw.org) 3.4 e oito programas de teste do
[SDL](https://www.libsdl.org) 2.30.11, com janela, tela cheia, mouse, teclado com acentos e
caixas de mensagem.

O que falta ou limita:

- Não há OpenGL. A `opengl32.dll` existe, porque os programas contam com ela, mas nunca cria um
  contexto.
- O ponteiro desenhado pelo programa vira a seta comum; o invisível fica invisível.
- Prender o ponteiro na janela (`ClipCursor`) é aceito, sem efeito.
- Um monitor, na resolução em que o computador iniciou. Não há janelas transparentes nem com
  recortes. A área de transferência não passa de um programa a outro.
- Só programas Windows abrem janelas. Os de Linux precisariam de um servidor Wayland ou X11.

## Como a etapa 5 funciona

Tudo fica na `janelas.dll`, dentro de cada programa. O kernel só ganhou janelas que não tomam o
foco, para os menus.

- **Fontes**: as Liberation do Ubuntu, que têm as medidas de Arial, Times New Roman e Courier New,
  em qualquer tamanho, com negrito e itálico. A leitura é da `ttf-parser` e o traçado, da
  `ab_glyph_rasterizer`. Sem o disco de dados, volta a fonte de largura fixa.
- **Controles**: menus, listas, caixas de escolha, barras de rolagem e texto em várias linhas são
  código próprio. As barras de ferramentas, abas, árvores, listas com colunas e calendários vêm da
  `comctl32.dll` do Wine, sem alteração, em um arquivo separado do disco
  ([terceiros.md](terceiros.md)).
- **Janelas prontas**: abrir e salvar arquivo, fonte, cor, localizar e substituir, da `comdlg32`,
  também são próprias.
- **Idioma**: de um programa que traz vários, os menus e textos saem em português; sem ele, em
  inglês.

Programas de terceiros testados à mão, sem alteração: o Bloco de Notas, o Campo Minado e o Relógio
do Wine 10, e o 7-Zip 26.06 de linha de comando. O "Substituir tudo" do Bloco de Notas fecha o
programa. Pela leitura do código dele, o defeito é dele: não reconhece o fim da busca.

O que falta ou limita:

- Não há objetos COM. As janelas de abrir arquivo novas (`IFileOpenDialog`), arrastar e soltar e
  boa parte dos programas grandes dependem deles.
- Não há temas: a `uxtheme` responde que estão desligados. Também não há texto rico (`riched20`), impressoras, GDI+ nem DirectWrite.
- Fontes trazidas pelos programas são ignoradas, e só há letras latinas, gregas e cirílicas.

## Como a etapa 6 funciona

O plano era o vkd3d-proton. As DLLs do Wine vieram antes porque já estavam no pacote de onde sai a
`comctl32`, e só precisavam de poucas funções que faltavam. Elas também traduzem o DirectX 12 para
Vulkan. O vkd3d-proton é o que o Proton usa nos jogos e continua sendo a troca provável quando os
jogos chegarem: as duas opções são arquivos comuns do disco.

- `d3d12.dll`, `dxgi.dll` e `wined3d.dll` ficam em `C:\Windows\System32`. As duas últimas são
  compiladas com o vkd3d 2.1, porque o do Wine 10 recusa os sombreadores dos jogos atuais
  ([terceiros](../terceiros/LEIAME.md)). Procuram a `vulkan-1.dll`, que é a nossa, e o registro diz ao Wine que use o Vulkan (`base.rs`).
- As `D3DKMT*` da `gdi32` (`windows/janelas/src/adapter.rs`) só dizem que existe uma placa.
- A permissão é a mesma do Vulkan: sem ela, o DirectX responde que não há placa.
- `directx.exe` desenha um triângulo, confere as cores e o mostra em uma janela. Os sombreadores
  dele, em `windows/programas/sombreadores`, foram compilados no próprio Fusao pela
  `d3dcompiler_47.dll` do Wine.

Programas de terceiros testados à mão em DirectX 12, na máquina virtual sem placa de vídeo:

- O jogo da cobrinha que vem de exemplo no motor [ggez](https://ggez.rs) 0.10, jogado com as setas.
  O motor, a [wgpu](https://github.com/gfx-rs/wgpu) 29 e o compilador de sombreadores DXC 1.10 não
  foram alterados. No jogo, uma linha escolhe o DirectX 12.
- O jogo de asteroides do mesmo motor, com os efeitos sonoros. Os dois foram compilados sem apoio a
  controles: com ele, o motor pede a `Windows.Gaming.Input`, que ainda não existe, e não abre.
- Um programa pequeno com a `SDL3.dll` 3.4.8 oficial do conda-forge, pelo desenhista `direct3d12`,
  com texturas, transparência e texto: 50 quadros por segundo.

O que falta ou limita:

- Nenhum jogo comercial foi testado. Os sombreadores vão até o modelo 6.0; os jogos que exigem
  o 6.6, malhas (*mesh shaders*) ou traçado de raios não abrem.
- O `d3dcompiler_47.dll` do Wine não compila tudo que o da Microsoft compila. Jogos prontos quase
  sempre trazem os sombreadores já compilados.
- O DirectX 11 e os anteriores não vão no disco.
- Fora da máquina virtual não há driver de Vulkan, e por isso o DirectX 12 também não abre.

Os sombreadores em `crates/venus/shaders` são compilados com
`glslangValidator -V --target-env vulkan1.0 triangulo.vert -o triangulo.vert.spv` (e o mesmo
para os outros).
