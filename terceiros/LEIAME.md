# DLLs compiladas para o Fusao

`dxgi.dll` e `wined3d.dll` são partes do [Wine](https://www.winehq.org) 10.0, sob a LGPL 2.1 ou
posterior ([texto da licença](https://www.gnu.org/licenses/old-licenses/lgpl-2.1.html)). As outras
DLLs do Wine vão no disco como saem do pacote do Ubuntu; estas duas são compiladas à parte porque:

- o [vkd3d](https://gitlab.winehq.org/wine/vkd3d) que vem no Wine 10, a versão 1.14, recusa os
  sombreadores dos jogos atuais (DXIL). Aqui ele é a 2.1, que os aceita até o modelo 6.0. Ele fica
  dentro da `wined3d.dll`, também sob a LGPL 2.1 ou posterior;
- a `dxgi.dll` responde que não sabe girar a tela mesmo quando o programa pede a posição normal, e
  o SDL3 desiste. `dxgi-rotacao.patch` corrige só isso.

O código-fonte completo é o dos três endereços abaixo, mais o que está nesta pasta:

- <https://archive.ubuntu.com/ubuntu/pool/universe/w/wine/wine_10.0~repack.orig.tar.xz>
- <https://archive.ubuntu.com/ubuntu/pool/universe/w/wine/wine_10.0~repack-12ubuntu1.debian.tar.xz>
- <https://archive.ubuntu.com/ubuntu/pool/universe/v/vkd3d/vkd3d_2.1+ds.orig.tar.xz>

`compilar.sh PASTA` baixa, confere e refaz as duas DLLs em uns 2 minutos, no Ubuntu 24.04. Para
usar outra versão, troque os arquivos desta pasta ou os de `C:\Windows\System32` no disco.
