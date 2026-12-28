# Software de terceiros no disco

As imagens do Fusao incluem estes arquivos do Ubuntu 26.04, sem nenhuma alteração. Eles não
fazem parte deste repositório: `cargo xtask imagem` os baixa e confere. A licença completa de
cada pacote vai no disco, em `/usr/share/doc/PACOTE/copyright`.

| Pacotes | O que são | Licença principal | Código-fonte |
|---|---|---|---|
| `libc6`, `libc-bin` 2.43-2ubuntu2 | glibc, o carregador `ld.so` e a localidade `C.utf8` | LGPL 2.1 ou posterior | [glibc_2.43-2ubuntu2.dsc](https://archive.ubuntu.com/ubuntu/pool/main/g/glibc/glibc_2.43-2ubuntu2.dsc) |
| `libstdc++6`, `libgcc-s1`, `libatomic1` 16-20260322-1ubuntu1 | Apoio a C, C++ e Rust | GPL 3 com a GCC Runtime Library Exception | [gcc-16_16-20260322-1ubuntu1.dsc](https://archive.ubuntu.com/ubuntu/pool/main/g/gcc-16/gcc-16_16-20260322-1ubuntu1.dsc) |
| `ca-certificates` 20260223 | Autoridades que assinam os certificados da internet, da lista da Mozilla, juntas em um arquivo só | MPL 2.0 | [ca-certificates_20260223.dsc](https://archive.ubuntu.com/ubuntu/pool/main/c/ca-certificates/ca-certificates_20260223.dsc) |
| `dash` 0.5.12-12ubuntu3 | `/bin/sh` | BSD de 3 cláusulas | [dash_0.5.12-12ubuntu3.dsc](https://archive.ubuntu.com/ubuntu/pool/main/d/dash/dash_0.5.12-12ubuntu3.dsc) |
| `fonts-liberation` 2.1.5-3build1 | Fontes com as medidas de Arial, Times New Roman e Courier New | SIL Open Font License 1.1 | [fonts-liberation_2.1.5-3build1.dsc](https://archive.ubuntu.com/ubuntu/pool/main/f/fonts-liberation/fonts-liberation_2.1.5-3build1.dsc) |
| `libtinfo6` 6.6+20251231-1 | Terminal | MIT (X11) | [ncurses_6.6+20251231-1.dsc](https://archive.ubuntu.com/ubuntu/pool/main/n/ncurses/ncurses_6.6+20251231-1.dsc) |
| `zlib1g` 1.3.dfsg+really1.3.1-1ubuntu3 | Compressão | zlib | [zlib_1.3.dfsg+really1.3.1-1ubuntu3.dsc](https://archive.ubuntu.com/ubuntu/pool/main/z/zlib/zlib_1.3.dfsg+really1.3.1-1ubuntu3.dsc) |
| `libwine` 10.0~repack-12ubuntu1, só os arquivos `notepad.exe`, `winemine.exe`, `clock.exe`, `comctl32.dll`, `d3d12.dll`, `d3d12core.dll`, `d3dcompiler_47.dll`, `msvcp140.dll`, `msvcp140_1.dll`, `msvcp140_2.dll`, `dsound.dll`, `xaudio2_7.dll`, `xaudio2_8.dll`, `xaudio2_9.dll`, `x3daudio1_7.dll`, `mfplat.dll`, `mfreadwrite.dll` e `rtworkq.dll` | Do Wine, para programas de Windows: bloco de notas, campo minado, relógio, controles (barras de ferramentas, abas, listas e árvores), DirectX 12, som (DirectSound, XAudio2 e as partes do Media Foundation que ele usa) e a biblioteca padrão de C++ | LGPL 2.1 ou posterior; o XAudio2 inclui a FAudio, de licença zlib | [wine_10.0~repack-12ubuntu1.dsc](https://archive.ubuntu.com/ubuntu/pool/universe/w/wine/wine_10.0~repack-12ubuntu1.dsc) |

Duas DLLs do Wine, `dxgi.dll` e `wined3d.dll`, são a exceção: vão compiladas neste repositório, com
uma versão mais nova do vkd3d e uma correção. São LGPL 2.1 ou posterior, e a pasta
[terceiros](../terceiros/LEIAME.md) traz os endereços do código-fonte, a alteração e a receita que
as refaz.

Cada `.dsc` lista os arquivos do código-fonte, que estão na mesma pasta do servidor. Uma vez
retirada do servidor principal, a versão continua no
[arquivo histórico do Launchpad](https://launchpad.net/ubuntu/+source/).

**Ao passar uma imagem adiante**, passe junto esse código-fonte ou estes endereços. As
entregas do projeto levam uma cópia na pasta `fontes-de-terceiros`. Quem recebe pode trocar
qualquer uma dessas bibliotecas por outra versão: são arquivos comuns da partição de dados.

O kernel usa a pilha TCP/IP [smoltcp](https://github.com/smoltcp-rs/smoltcp) 0.14, de código
aberto (0BSD). Os registradores das placas Realtek vêm das folhas de dados publicadas e do
driver `re` do FreeBSD, consultado para os modelos que elas não cobrem; nada dele foi copiado.

Nenhum arquivo da Microsoft é incluído. As DLLs do sistema são código próprio deste projeto, menos
as do Wine na tabela acima, que ficam como arquivos separados em `C:\Windows\System32`. O programa
de teste `directx.exe` usa a crate [windows](https://github.com/microsoft/windows-rs) (MIT ou
Apache 2.0), que só tem definições: nenhum código das DLLs da Microsoft.
