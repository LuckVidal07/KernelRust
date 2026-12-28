# Testar em um PC de verdade

Esta versão ainda **não** rodou em nenhum computador de verdade, só em máquinas virtuais. O
teste é opcional. O pior resultado esperado é a tela parar ou ficar preta: segure o botão de
ligar por alguns segundos, retire o pendrive e ligue de novo.

## O que o Fusao faz e não faz com o seu PC

- Iniciado por USB, ele **não acessa os discos internos**: nem chega a ligar os controladores
  deles, SATA ou NVMe. Em máquina virtual, os outros discos continuaram idênticos, byte a byte.
- Ele grava só na partição `Fusao dados` do próprio pendrive.
- Com o cabo de rede ligado, ele pede um endereço ao roteador, como qualquer PC. Nenhum programa
  usa a rede sem a sua permissão. Para testar sem rede, basta deixar o cabo desligado.
- Ele não altera a configuração da placa-mãe nem o relógio, e não instala nada.

## Riscos

- **Gravar a imagem apaga o pendrive inteiro.** Escolher o disco errado nesse passo apagaria
  outro disco. Desconecte antes os outros pendrives e HDs externos.
- **Mexer no Secure Boot pode fazer o Windows pedir a chave de recuperação do BitLocker.**
  Tenha a chave em mãos antes (ela costuma estar em <https://aka.ms/myrecoverykey>), ou
  suspenda o BitLocker no Painel de Controle. Se o Secure Boot já estiver desligado, não há
  o que mudar.
- É um kernel novo: um defeito pode travar o PC. Salve seu trabalho e desligue o Windows
  antes, sem deixá-lo em hibernação.

## Preparar

1. No Windows, abra `msinfo32` e veja "Modo da BIOS" (precisa ser UEFI) e "Estado da
   Inicialização Segura".
2. Com um pendrive vazio, abra o [Rufus](https://rufus.ie), escolha o pendrive em
   "Dispositivo", selecione `dist/fusao.img` e clique em Iniciar. Confira o nome e o tamanho do
   pendrive antes de confirmar.
3. Se o Windows oferecer formatar o pendrive depois disso, recuse.

## Iniciar

1. Ligue o teclado direto no PC, com o pendrive em uma das portas USB de trás.
2. Reinicie e abra o menu de boot (em placas Gigabyte, normalmente **F12**; também dá para
   entrar na BIOS com **Del** e usar "Boot Override"). Escolha a opção do pendrive que começa
   com **UEFI**.
3. Se a placa recusar por segurança, o Secure Boot está ligado. Leia o risco acima antes de
   desligá-lo na BIOS, em "Boot". Religue-o depois do teste.

Na primeira vez aparece o autoteste, que leva alguns segundos. Depois vêm o console `fusao>` e a
barra de tarefas: clique em **Fusao** ou aperte a tecla Windows para abrir o menu. O teclado começa
como Estados Unidos (Internacional), com teclas mortas. No console, experimente:

    hardware
    ola João
    ola.exe Maria
    disco
    rede
    ping 1.1.1.1
    registro
    desligar

## Se algo falhar

O diagnóstico é gravado sozinho no pendrive, em `sistema/registro.txt` da partição
`Fusao dados`, que o Windows abre. Se o sistema parou antes disso, uma foto da tela serve.
O registro traz os modelos das peças e dos dispositivos USB, e o que os programas mostraram.

| O que aconteceu | O que isso indica |
|---|---|
| O pendrive não aparece no menu | Imagem gravada em outro modo, ou "CSM" ligado: procure a opção "UEFI" |
| "Security violation" ou parecido | Secure Boot ligado |
| Tela parada em "carregando o kernel" | Falha antes de o kernel assumir a tela: mande uma foto |
| O console aparece, mas o teclado não responde | Tente outra porta USB e, se tiver, um teclado com fio |
| `rede` diz que não há placa, ou fica sem endereço | O driver nunca rodou nesta placa: grave o `registro` e mande o arquivo |
| Para logo depois da linha "Relógio" | Um dos núcleos parou o sistema ao ser ligado: mande uma foto |
| `som.exe teste` não faz barulho | Confira o volume na barra e se a caixa ou o fone está na saída verde da placa-mãe: o som não sai pelo monitor. Se continuar, mande o `registro` |
| "nenhum disco de dados" | O driver não leu o pendrive: tente outra porta |

Para usar o pendrive normalmente de novo, apague as partições dele no Gerenciamento de Disco
do Windows ou formate-o com o próprio Rufus.

## O que esperar nesta versão

- Todos os núcleos do processador são usados: a linha "Núcleos" do início diz quantos, e
  `nucleos medir` mostra o ganho. Isso só foi testado em máquinas virtuais.
- A placa de vídeo só mostra a imagem que o firmware preparou, sem aceleração.
- A rede funciona só por cabo e com placas Realtek, como a da B550M AORUS ELITE. O driver dela foi
  escrito pela documentação e testado só com a placa parecida que a máquina virtual oferece.
- O som sai só pela placa-mãe (caixa ou fone na saída verde), nunca pelo monitor, e só em programas
  Windows: digite `som.exe teste`. O driver segue a especificação comum a essas placas, mas só foi
  testado em máquinas virtuais. Comece com o volume baixo.
- Não há Wi-Fi. Janelas funcionam (`janela.exe`, `controles.exe`), sem aceleração.
- Teclados e mouses funcionam no modo simples do USB. As teclas de volume de muitos teclados
  usam outro modo e podem não funcionar, e o mouse
  é reconhecido e usado nas janelas, mas não no console.
