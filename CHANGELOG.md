# Changelog

As mudanças deste repositório ficam registradas aqui. O histórico de antes da separação
(2026-11-25) está no CHANGELOG.md da família. Cada versão publicada tem a sua
seção, com a data da tag.

## [Não lançado]

## [0.2.0-dev.85] - 2026-12-24

### Novo
- UTSim 3D: prioridade na junção de esteiras. Quando dois ou mais ramos chegam na mesma esteira, o painel dela tem **Quem entra primeiro**: a ordem das ligações (como sempre foi), quem espera há mais tempo, um de cada ramo por vez, ou prioridade por ramo, com um campo para cada lugar da fila. O relatório do estudo mostra a regra (família v0.30.0).

### Corrigido
- UTSim 3D: o botão **Executar** roda o número de **Replicações** do modelo. Antes rodava sempre o do painel Simular, que começava em 5, e o campo do modelo não valia. O número digitado no painel Simular continua servindo para uma rodada diferente sem mudar o modelo: vale até o campo do modelo mudar ou outro modelo abrir. O guia da primeira linha ficou um passo mais curto.

## [0.2.0-dev.84] - 2026-12-23

### Novo
- Relatório completo do estudo, em PDF e HTML, nas 5 línguas. No UTSim 3D fica em **Análise > Relatório do estudo...** e na aba **Relatório** da janela Resultados; na linha de comando, `utsim relatorio`. Traz capa, resumo em uma página em linguagem simples, imagem do modelo, objetos e parâmetros, dados de entrada com a origem de cada distribuição, como a simulação rodou, resultados com intervalo de confiança, ocupação, filas e gargalo, comparação de cenários e avisos. Quem emite escolhe as seções. A que não tem dados fica de fora, e o fim do relatório diz qual e por quê. Os números são os da janela Resultados, e um teste compara as células das duas tabelas (crate nova `utsim-relatorio`; usa a imagem nos relatórios da família v0.29.0).
- Guia **Da primeira linha ao relatório** (`docs/guias/primeira-linha`), para quem nunca abriu o UTSim: montar uma linha, rodar, ver o gargalo, testar uma mudança e emitir o relatório. O roteiro `g4_guia_primeira_linha.json` segue o guia inteiro na interface e confere cada passo, e `scripts/guia.sh` refaz as figuras, o HTML e o PDF.

## [0.2.0-dev.83] - 2026-12-22

### Novo
- UTSim 3D: vias de empilhadeira com curvas. A entrada **Via de empilhadeira** da Biblioteca (grupo Mover) arma a ferramenta Trajeto para desenhar a rede de caminhos por nós, com o raio de cada curva, os encaixes, a prévia do comprimento e da rampa, o arraste dos nós, a alça de curvar, o paralelo, o giro e o desfazer que as esteiras já tinham. O raio de partida é 1,5 m, e o painel avisa curva mais fechada que isso e rampa acima de 10 %.
- Uma via é um trecho da rede: as pontas são nós da rede, e os nós do meio só dão a forma. Começar ou acabar num nó, ou na linha de outra via, liga as duas (a rede ganha um nó ali). No painel da via ficam a mão dupla, a capacidade, inverter o sentido, juntar com a via seguinte, pôr um nó da rede num nó do meio e excluir.
- As empilhadeiras e os AGVs percorrem a curva: o menor caminho e o tempo de viagem usam o comprimento dela, e a capacidade vale para a via inteira (família v0.28.0, campo `via` da aresta). A ferramenta Rede e o visualizador desenham e selecionam a via pela curva. Os modelos antigos abrem e dão os mesmos resultados.
- UTSim 3D: as vias de empilhadeira têm piso pintado. Faixas nas duas bordas (2,5 m de largura) seguem a curva, e setas no chão mostram o sentido nas vias de mão única. A faixa se abre onde duas vias se encontram, e o trecho elevado não é pintado.
- UTSim 3D: janela **Créditos**, no menu Ajuda. Lista os pacotes de modelos e animações de terceiros com autoria, licença, endereço e a frase de atribuição quando a licença pede, o motor Godot, as fontes e as bibliotecas Rust, cada um com o texto da licença. Um teste falha quando uma pasta de `assets/terceiros` fica fora da lista, e `scripts/creditos.py --conferir` diz se a lista das bibliotecas está velha.

## [0.2.0-dev.82] - 2026-12-15

### Novo
- Um teste compara cada arquivo de textos (`idiomas/<língua>/godot.ftl` e `editor.ftl`) com o de português. Ele falha quando uma chave existe numa língua e falta noutra, quando sobra uma chave ou quando os argumentos diferem. Usa a conferência da família (`utsim_idiomas::conferencia`).

### Corrigido
- UTSim 3D nas outras línguas: uma passada nas telas mais usadas (Propriedades, Resultados, Chegadas, gêmeo) em inglês, espanhol, francês e italiano. Cerca de 130 textos que saíam só em português passam a seguir a língua da interface, nas 5 línguas. **Propriedades**: o título da seção Qualidade, Segurança e Manutenção; as unidades dos campos ("itens", "anos", "graus", "m/u.t."); os eixos da ponte rolante; o resumo do trajeto desenhado; os rótulos do separador; e as mensagens de campo recusado. **Resultados**: o botão Cancelar da simulação, o selo "gargalo" na tabela, o eixo dos histogramas, o exemplo dos cenários, as mensagens dos cenários e da otimização, a janela de ajuste de distribuições e o PERT/CPM. **Chegadas**: o cabeçalho da tabela, a unidade do ciclo e o exemplo de rótulo. **Na vista 3D**: "recebidos" na Saída, "criados" na Fonte, o tipo de chegada da Fonte (tabela, sequência, horário, lote), o tipo e o nível das zonas de risco e os EPI que faltam. **Gêmeo**: as mensagens do endereço do espelho. **Janelas de arquivo**: títulos e filtros. Também a dica da câmera e do modo andar, e o aviso de modelo em edição por outro app.
- As mensagens de erro dessas telas dizem o que fazer, além do que deu errado. Por exemplo: falta a porta do painel do gêmeo (com um exemplo de endereço); o espelho está num formato que este UTSim não lê (atualize pelo launcher); uma linha dos cenários está mal escrita (o formato certo); não deu para gravar um arquivo (veja a pasta); o modelo não tem rede de caminhos (desenhe uma).
- Em francês, "Afficher les obstacles et les dégagements" quebrava em duas linhas no pé do painel esquerdo e a segunda ficava escondida: o painel passa a reservar a altura que o texto ocupa.
- A ajuda de idioma nas Configurações não diz mais que só algumas telas mudam de idioma.

## [0.2.0-dev.81] - 2026-12-15

### Novo
- UTSim 3D, resumo da Qualidade na aba **Qualidade** do nó: os **controles atrasados**. Para cada linha do plano de controle do nó com intervalo (o "a cada N h" que o UTSim Qualidade grava na linha, família v0.26.0), a aba diz quando foi o último lançamento (em UTC, como gravado) e se o controle está **atrasado** (há quanto tempo), **nunca medido**, **vence logo** (na próxima hora) ou **em dia** (vence em quanto tempo), pela mesma regra da tela Controles do app, na mesma ordem (atrasados primeiro, o mais antigo antes; depois os nunca medidos, os que vencem logo e os em dia). Atrasado e nunca medido saem em vermelho, vence logo em âmbar, e o título conta os atrasados e os nunca medidos. Uma linha sem intervalo não entra. O resumo é refeito a cada minuto, então um controle fica atrasado na aba sem precisar de lançamento novo. A unidade de exemplo dos testes é gravada de novo pelo código do app (v0.64.0), agora com o intervalo nas linhas do plano, e o teste confere a mesma situação de cada linha que a tela Controles dá; roteiro `g4_qualidade_no.json`.

## [0.2.0-dev.80] - 2026-12-14

### Novo
- Gêmeo digital: a medida **por característica** (`Characteristic`, `Caracteristica`) no mapeamento do `.gemeo.ron`, com o campo `characteristic` (`caracteristica`) na regra, com os mesmos nomes da `utsim-gemeo` da família v0.26.0. Cada leitura boa é uma peça medida (o mesmo valor duas vezes são duas peças), com escala, deslocamento e `min`/`max` como nas outras medidas; vai só para a gravação, onde o UTSim Qualidade a lê nas cartas de controle da linha do plano daquele nó e daquela característica, e a sombra e os alertas a ignoram. O nome é conferido com as características que o nó declara no modelo (`quality.characteristics`): um nome que não está lá, ou nenhum, é recusado com a lista dos nomes do nó; um nó sem características no modelo aceita qualquer nome. Um teste grava uma sessão com o diâmetro de cada peça e a lê pela `utsim-gemeo` da família (`measurements`), com os mesmos valores. Família v0.26.0 (e o UTSim Ambiental na mesma família).

## [0.2.0-dev.79] - 2026-12-14

### Novo
- Nenhum arquivo ruim derruba o app. No UTSim 3D, cada arquivo que não dá para ler é recusado com uma mensagem que diz o arquivo, o que há de errado e **o que fazer**, nos 5 idiomas: modelo cortado ou vazio (corrigir o ponto indicado num editor de texto ou abrir uma cópia anterior), salvo por um UTSim mais novo (atualizar o UTSim), que sumiu (movido ou renomeado), reprodução `.json` cortada ou que não é reprodução (gravar de novo). O **espelho do gêmeo** que não é um espelho legível passa a ser recusado na hora, com o arquivo e qual escolher, em vez de uma vista que nunca vem. Na aba **Qualidade** do nó, um arquivo da unidade que não dá para ler é nomeado ("ops/....json") e fica fora do resumo, com o resto da unidade aparecendo; um `unidade.json` estragado diz o que fazer, e abrir o modelo de novo lê a unidade de novo. No gêmeo, uma gravação cortada no meio da última linha (o gêmeo parou enquanto a escrevia) é reproduzida sem ela, com aviso; uma linha estragada no meio diz o arquivo, a linha e o que fazer; e uma regra do `.gemeo.ron` para um objeto que não existe lista os objetos do modelo. Roteiro `g4_arquivos_ruins.json` (os roteiros ganham os passos `escrever`, `copiar` e `"falha": true` em `abrir`) e testes em `utsim-twin` (`arquivos_ruins.rs`), `arquivo_ruim.rs` e `qualidade_no.rs`.

## [0.2.0-dev.78] - 2026-12-14

### Novo
- UTSim 3D com modelos grandes: abrir um modelo de 500 objetos caiu de 0,8 s para 0,35 s e cada edição dele de 0,8 s para 0,3 s (ponte otimizada, com janela; na ponte de depuração, de 5,0 s e 2,6 s). A lista dos presets das linhas especializadas na biblioteca do editor passa a ser feita uma vez só (antes, cerca de 1 s a cada mudança do documento na depuração), e o painel de propriedades calcula os campos de dados só do objeto selecionado (antes, do modelo inteiro, com custo que crescia com o quadrado dos objetos). `scripts/desempenho_3d.sh` mede abrir, editar, desfazer, simular e tocar com 100 e 500 objetos pelo roteiro `godot/roteiros/d1_desempenho.json`; os roteiros ganham o tempo de um passo (`"cronometro"`) e o passo `medir` com `tempos` (as partes de cada reconstrução da cena) e `tocar: false` (medir parado). Números e metas em `docs/desempenho.md`.

## [0.2.0-dev.77] - 2026-12-14

### Novo
- Gêmeo digital: as medidas **refugo** (`Scrap`, `Refugo`) e **retrabalho** (`Rework`, `Retrabalho`) no mapeamento do `.gemeo.ron`, com os mesmos nomes da crate `utsim-gemeo` da família, que os apps da qualidade usam para ler a gravação. Antes, um mapeamento com refugo, aceito pela família, não abria no gêmeo do simulador. São contadores como entradas e saídas (total, pulso, `rollover`, e a validação recusa duas regras contando o mesmo refugo). A sombra e os alertas os ignoram: eles vão só para a gravação. Um teste grava uma sessão com refugo e retrabalho e a lê pela `utsim-gemeo` da família, com as mesmas contagens por dia.

## [0.2.0-dev.76] - 2026-12-14

### Novo
- UTSim 3D, resumo da Qualidade na aba **Qualidade** do nó: a linha de cada NC aberta diz **quem operava** quando ela foi feita ("operador: Bruno"), quando o UTSim Qualidade registrou. As reclamações de cliente ainda sem resposta entram nas ações em aberto como **Resposta ao cliente**, com o prazo de resposta, como na lista de ações do app. As regras da aba passam a ser as da família (`utsim_qualidade_core`): `no::do_no` (postos, linhas do plano de controle, NCs e 8Ds do nó), `acoes::em_aberto`, `coleta` (limites da linha, lançamentos e subgrupos) e `instrumentos`, as mesmas funções que o app usa, no lugar das cópias do simulador. A unidade de exemplo dos testes é gravada de novo pelo código do app (agora com o operador numa NC).

### Alterado
- Usa a família pela tag v0.24.0 (antes v0.3.1), e o núcleo do UTSim Ambiental pelo commit que passa para ela (9f0385e). Nenhuma mudança de API atinge o simulador: a família só acrescentou, e o `Measure` do gêmeo do simulador (`utsim-twin`) é próprio, sem os novos `Scrap` e `Rework` do `utsim-gemeo`. O simulador se comporta igual.

## [0.2.0-dev.75] - 2026-12-11

### Novo
- UTSim 3D, resumo da Qualidade na aba **Qualidade** do nó: o **veredito do MSA** de cada instrumento. Ao lado da validade do último estudo de MSA, a aba diz se ele **aprovou**, deixou **condicional** ou **reprovou** o instrumento, pelo mesmo cálculo dos estudos que a tela Instrumentos do UTSim Qualidade usa (o da família, `utsim_estudo::calculo::calcular`). O reprovado sai em vermelho e entra na contagem do título ("1 com MSA reprovado"), e o condicional sai em âmbar. O cadastro dos instrumentos, o último MSA e os vencimentos passam a vir dos tipos da família (`utsim_qualidade_core::instrumentos`), no lugar da cópia local. A unidade de exemplo dos testes é gravada de novo pelo código do app, agora com as tabelas dos estudos de MSA, e o teste confere os mesmos vereditos.

## [0.2.0-dev.73] - 2026-12-04

### Novo
- UTSim 3D, resumo da Qualidade na aba **Qualidade** do nó: os **instrumentos de medição** (terceira etapa). Para cada instrumento cadastrado no UTSim Qualidade num posto do nó, a aba mostra a **próxima calibração** (a última mais o intervalo) e **até quando o MSA vale** (a data do último estudo de MSA das Ferramentas que diz o instrumento, pelo código sem diferença de maiúsculas, mais a validade do MSA do instrumento), em vermelho quando um deles venceu e em âmbar quando vence nos próximos 30 dias, como na tela Instrumentos do app. São só as datas: o veredito do MSA fica no UTSim Qualidade, porque o cálculo dele vem numa família mais nova que a do simulador. A unidade de exemplo dos testes ganha instrumentos e estudos de MSA gravados pelo código do app, e o teste confere os mesmos vencimentos da tela Instrumentos.

## [0.2.0-dev.72] - 2026-12-03

### Novo
- UTSim 3D, resumo da Qualidade na aba **Qualidade** do nó: as **cartas de controle** (segunda etapa). Para cada linha do plano de controle do nó (de um posto dele, ou de uma característica dele no modelo), a aba diz o **último sinal**: o subgrupo, o dia do lançamento que o trouxe, a regra e o painel da carta, em vermelho quando o sinal está no último subgrupo; ou "sem sinal em N subgrupos", "sem medições lançadas" ou "sem limites congelados". O sinal é calculado na leitura, nada novo é gravado: os limites congelados da linha (os do nó; sem eles, os sem nó; ou o único registro da característica) aplicados na fase II a todas as medições lançadas na linha (`cep_medicoes`), em ordem, com as regras Western Electric, pela mesma função da família (`cep::fase2`) que a coleta do UTSim Qualidade usa. A unidade de exemplo dos testes ganha linhas do plano, limites e lançamentos feitos pela coleta do app, e o teste confere que o simulador acha o mesmo último sinal.

## [0.2.0-dev.71] - 2026-12-03

### Novo
- UTSim 3D: a aba **Qualidade** do nó mostra, só para leitura, o que o UTSim Qualidade registrou para ele (primeira etapa do resumo da Qualidade). Quando o modelo está numa pasta de unidade do UTSim Qualidade (em `modelos/` ou em qualquer pasta abaixo do `unidade.json`), aparecem no alto da aba a unidade e os postos ligados ao nó, as **não conformidades abertas** (data, defeito, peças e prazo) e as **ações em aberto** dos 8D e das NC do nó (contenção, corretivas, preventivas e a disposição de cada NC, pelo prazo), com as de prazo vencido em vermelho e até 5 linhas por lista. O botão **Abrir no UTSim Qualidade** fica logo acima. As regras são as do app: um posto é do nó quando aponta este objeto deste modelo; uma NC, quando aponta o nó ou um posto dele; um 8D, quando é de um posto dele ou nasceu de uma NC dele. A unidade fica aberta e é relida a cada 4 s, então o que outra pessoa grava pelo Drive aparece sem reabrir o modelo. Um modelo salvo fora de uma unidade mostra onde salvá-lo para ver o resumo. A leitura usa a família 0.3.1 (`utsim-posto`); NC e 8D são lidos por registros próprios, com todos os campos opcionais. Teste com uma unidade gravada pelo código do UTSim Qualidade (`godot/roteiros/unidade_qualidade/`, com o resultado do app em `esperado.json`) e roteiro `g4_qualidade_no.json`.

## [0.2.0-dev.70] - 2026-12-03

### Corrigido
- UTSim 3D, desenho por nós: o painel de desenho ainda chamava o corredor desenhado de "caminho". O resumo agora diz "N trajeto(s) no piso", e o campo, "Largura do trajeto (m)", nas 5 línguas.

## [0.2.0-dev.69] - 2026-12-03

### Alterado
- UTSim 3D, desenho por nós: a faixa de ferramentas ganha o botão **Trajeto**, entre Corredor e Zona, que arma a última ferramenta de trajeto usada (no começo, a Esteira desenhada); a tecla **T** faz o mesmo e, de novo, volta ao Selecionar. Na Biblioteca de objetos, "Caminho no piso" passa a se chamar **Corredor desenhado** (o que ele cria é um corredor, que aparece na Árvore do modelo junto com os da ferramenta Corredor), e as três ferramentas de desenho mostram o nome na língua da interface.

## [0.2.0-dev.68] - 2026-12-03

### Novo
- UTSim 3D, esteiras e caminhos desenhados por nós: **encaixe que se vê**. Ao desenhar, um marcador no cursor mostra o encaixe do próximo nó: quadrado na porta, losango no nó, T na linha de outra esteira, traço com linha tracejada na direção do trecho anterior ou no passo de 15°, cruz na grade; antes do primeiro nó também. Na grade, um nó a menos de 15 cm do X ou do Y de um nó já posto se alinha com ele, e linhas tracejadas mostram o alinhamento (a barra de estado diz "alinhado com um nó"). **Alt** ao clicar põe o nó onde está o mouse, sem encaixe. O painel de desenho explica os marcadores. Nos roteiros, `clicar` aceita `"alt": true`. Roteiro `g4_trajetos_encaixe.json`.

## [0.2.0-dev.67] - 2026-12-03

### Novo
- UTSim 3D, esteiras e caminhos desenhados por nós: **curvas suaves por padrão**. O raio de desenho das curvas começa no raio mínimo do tipo (esteira 0,8 m, caminho no piso 0,5 m); 0 continua fazendo quina viva. Onde o trajeto vira numa curva mais fechada que o mínimo (quina viva ou trechos curtos demais para o raio), o painel avisa com os nós, e a leitura ao desenhar avisa na curva que está sendo feita. O botão **Arredondar as quinas** põe em cada nó do meio o maior raio que cabe, até o raio de desenho (no mínimo o do tipo), num passo de desfazer. Roteiro `g4_trajetos_curvas.json`.

## [0.2.0-dev.66] - 2026-12-02

### Novo
- UTSim 3D, esteiras e caminhos desenhados por nós: **comprimento e velocidade por trecho**. Com dois nós vizinhos selecionados, o painel do trajeto mostra a seção do trecho: **Comprimento do trecho (m)**, de nó a nó (o nó de depois anda na direção do trecho, com a mesma inclinação, e os nós seguintes e as pontas ligadas vão junto, num passo de desfazer), o tempo de passagem pelo trecho e **Velocidade deste trecho (m/s)**: outra velocidade divide a esteira nas pontas do trecho, e o pedaço fica com ela (o motor tem uma velocidade por esteira, e o arquivo do modelo não muda). O painel da esteira ganha também o campo **Velocidade (m/s)**, o mesmo das Propriedades. Roteiro `g4_trajetos_trecho.json`.

## [0.2.0-dev.65] - 2026-12-02

### Novo
- UTSim 3D, esteiras desenhadas por nós: **desvio e junção a partir de um nó**. Uma esteira que começa num nó do meio de outra se desvia dela, e uma que acaba ali se junta a ela: a outra é dividida nesse nó, sem nó novo em cima. Para começar o desvio, clique no nó do meio e clique de novo. No painel da esteira que se divide, a seção **Desvio** mostra a **Regra do desvio** (a regra de saída das Propriedades: primeira livre, rodízio, aleatória ou pesos) e, com pesos, um peso por saída com a parte de cada uma em %. Na vista, um losango marca o nó de desvio, com a regra ou as % por cima, e outro marca a junção; o painel da junção avisa que as peças entram na ordem de chegada. Roteiro `g4_trajetos_desvio.json`.

## [0.2.0-dev.64] - 2026-12-02

### Alterado
- UTSim 3D, esteiras e caminhos desenhados por nós: os nós ligados andam juntos. Arrastar a ponta de uma esteira desenhada leva as pontas das esteiras ligadas a ela que estão no mesmo lugar (a seguinte em série, as duas metades e a esteira que chega ou sai num T), num só passo de desfazer; numa queda entre esteiras, as duas pontas andam o mesmo tanto e a queda fica. Entre caminhos no piso, as pontas no mesmo lugar andam juntas. As setas e o perfil fazem o mesmo. Com Alt ao arrastar, o nó se solta delas. Durante o arrasto, a leitura diz quantas pontas vão junto, e o nó não encaixa nelas.

## [0.2.0-dev.63] - 2026-12-01

### Corrigido
- UTSim 3D, esteiras e caminhos desenhados por nós: com dois nós vizinhos selecionados, Del pergunta se apaga o trecho entre eles (como o botão "Apagar o trecho entre os nós"), só os dois nós, ou nada. Antes apagava os nós sem perguntar. Os textos que ainda saíam só em português passam a seguir a língua da interface: o tipo de encaixe na barra de estado, a leitura ao desenhar (trecho, total, acima do máximo, digitado) e ao arrastar (posição, giro, eixo travado), o resumo do trajeto no painel e o título do perfil. Um teste confere que todas as entradas da Biblioteca de objetos têm nome nas 5 línguas.

## [0.2.0-dev.62] - 2026-12-01

### Novo
- UTSim 3D: com o espelho do gêmeo ligado, a faixa de ferramentas ganha a chave **Real | Simulado | Comparar** (também no menu Simulação). **Real** mostra a fábrica agora e pausa o relógio; **Simulado** volta à reprodução do modelo com o espelho ainda ligado (o selo continua dizendo a situação); **Comparar** reproduz a simulação com a fase real de cada objeto marcada no piso e, no rótulo, onde a fábrica e o modelo diferem (`real: falha · modelo: operando`, `conteúdo real: 9`), atualizado também com o relógio parado. Executar com a vista em Real passa para Simulado em vez de desligar o espelho. Na ponte, `UtsimPlayback.frame_comparar`.

## [0.2.0-dev.61] - 2026-12-01

### Novo
- UTSim 3D: **Simulação › Gêmeo ao vivo (espelho)…** mostra a fábrica real na vista 3D. Lê o arquivo que `utsim gemeo … --espelho` escreve (`<modelo>.espelho.json` ao lado do modelo, ou o escolhido) e, sobre a cena do modelo, pinta cada objeto lido pelo gêmeo com a cor da fase real (as mesmas cores de estado da reprodução: operando, setup, parada, falha), com uma marca no piso na mesma cor, o rótulo `nome · fase` com o conteúdo, as peças reais nas filas e estações, e o clipe do elemento Blender do estado real. Um selo no alto da vista diz a situação com a hora da última leitura: **AO VIVO** (verde; "gravação" quando vem de uma reprodução), **sem leituras novas há N s** (âmbar), **sem conexão** com o gêmeo ou com um CLP (vermelho) e **sessão encerrada**. O mesmo item do menu desliga o espelho, e Parar também. Na ponte, `UtsimPlayback.frame_real`. Roteiro `g4_gemeo_espelho.json`.

## [0.2.0-dev.60] - 2026-12-01

### Novo
- Gêmeo digital: o **espelho**, o estado ao vivo da fábrica para a vista 3D. `utsim gemeo modelo.ron --espelho estado.json` reescreve a cada 200 ms um JSON pequeno (formato 1) com, por objeto, a fase real (operando, setup, parada, falha), o nome do estado lido, desde quando, o conteúdo, as entradas e as saídas; mais os KPIs da última janela, o estado das conexões, a hora da última leitura e há quanto tempo ela chegou. O painel serve o mesmo em `/api/gemeo/espelho`. `utsim gemeo reproduzir pasta --velocidade 10 --espelho estado.json` passa uma gravação no ritmo em que aconteceu (10 vezes mais rápido), com o espelho e, com `--painel`, o painel acompanhando, sem rede; a reprodução de uma vez continua a mesma, e um modelo relativo da gravação é procurado também ao lado da pasta das gravações. Na ponte do UTSim 3D, a classe `UtsimEspelho` lê o arquivo ou o painel numa thread e diz se os dados estão ao vivo, velhos, sem conexão ou encerrados. Gravação de exemplo em `examples/gemeo/gravacoes/` (a linha lida a cada 1 unidade, gerada por `cargo run -p utsim-twin --example gravar_exemplo`), e o `.gemeo.ron` do exemplo passa a ler também as peças em processo da máquina.

## [0.2.0-dev.59] - 2026-11-30

### Alterado
- `utsim-view` (o editor e visualizador anterior): os tipos de objeto passam a aparecer com os mesmos nomes do UTSim 3D (Fonte, Fila, Processador, Combinador, Separador, Saída, Rack) na paleta, nas propriedades, na lista de objetos e nos resultados, nas 5 línguas (em inglês: Source, Queue, Processor, Combiner, Separator, Sink, Rack). O nome dado a um objeto novo e a ferramenta Ligar continuam como eram nesse programa.

## [0.2.0-dev.58] - 2026-11-30

### Alterado
- UTSim 3D: o painel **Propriedades** abre com o nome do objeto selecionado e o tipo dele ao lado, numa etiqueta. As conexões de entrada aparecem uma por linha, sob o título **Conexões de entrada**, abaixo das de saída. A barra de estado fica mais fina e mostra, à direita, os números do modelo: no Editar, quantos objetos ele tem e quantos estão selecionados; no Simular, as replicações e o gargalo da última rodada.
- UTSim 3D: a lista de objetos vira a **Árvore do modelo**. Os objetos ficam debaixo do seu tipo (Fonte, Fila, Processador...), na ordem do fluxo, com a contagem de cada tipo; um clique no tipo recolhe ou abre a lista dele, e a busca abre o que encontrar. No Simular o painel esquerdo fica em três partes (Execução, Árvore do modelo, Exibição); a árvore mostra os tipos com o nome das telas, não mais o do arquivo (`Source`, `Queue`). "Simular de novo" passa a se chamar **Executar de novo** e "Rótulos", **Nomes dos objetos**.

## [0.2.0-dev.57] - 2026-11-30

### Alterado
- UTSim 3D: o alto da janela passa a ter uma **linha de menus** (Arquivo, Editar, Exibir, Simulação, Análise, Ajuda), com todos os comandos e os seus atalhos, e, abaixo dela, a **faixa de ferramentas** com o que se usa o tempo todo. O menu "Mais" deixa de existir: numa janela estreita, só saem da faixa os grupos que também estão num menu. A grade e as conexões da vista 3D ficam no menu Exibir; alinhar, distribuir, copiar e colar, no menu Editar; Configurações, também no menu Arquivo.
- UTSim 3D: os **controles da simulação** vão para a faixa de ferramentas. No Editar, **Executar** (`F5`) roda as replicações e já começa a reproduzir a primeira. No Simular: **Reiniciar** (`F6`), **◀ Passo** e **Passo ▶** (`Shift+F10` e `F10`), **Executar** ou **Pausar** (`F5` ou Espaço), **Parar** (`Shift+F5`, volta ao Editar), a velocidade e o relógio (tempo atual sobre o tempo de parada). Sobre a vista 3D fica só a linha do tempo. Os atalhos de antes continuam valendo.
- UTSim 3D: os objetos passam a ter os nomes usuais da simulação de eventos discretos. Chegada vira **Fonte**, Espera vira **Fila**, Processo vira **Processador**, Montagem vira **Combinador**, Desmontagem vira **Separador** e Porta-paletes vira **Rack**; Saída, Esteira, Transportador, Operador e os demais ficam como estão. O mesmo nome aparece na Biblioteca de objetos, na lista de objetos, nas propriedades e nos resultados, nas 5 línguas (em inglês: Source, Queue, Processor, Combiner, Separator, Sink, Rack). Um objeto novo recebe o nome do tipo (`fonte`, `fila`, `processador`, `combinador`, `separador`, `rack`). O arquivo do modelo não muda (`Source`, `Queue`, `Processor`...): os modelos já gravados abrem como antes e ficam com os nomes que têm.
- UTSim 3D: a ferramenta Ligar passa a se chamar **Conectar**, e as ligações entre objetos, **conexões** ("Conexões de saída (portas)" e "Conexões de entrada" nas propriedades). A tecla continua `L`. A Biblioteca passa a se chamar **Biblioteca de objetos**.

### Corrigido
- UTSim 3D: a lista "Regra de saída" mostrava o código interno da opção (`godot-opcao-primeira-livre`) no lugar do texto.
- UTSim 3D: com a interface em inglês, espanhol, francês ou italiano, o gesto de conectar dois objetos era tratado como o de desconectar, porque a decisão lia o começo do texto em português. Agora ela vem do próprio gesto.

## [0.2.0-dev.56] - 2026-11-30

### Alterado
- UTSim 3D: um rastro longo abre sob demanda. A reprodução abre com a cena dos primeiros dois milhões de registros (`Scene::build_head` da família v0.3.1) e a do rastro todo é montada numa thread; quando fica pronta, toma o lugar da primeira sem montar a cena de novo, com os mesmos quadros. Enquanto isso, o relógio não passa de onde a primeira responde igual ao rastro todo, e a barra de estado avisa. Medido em release (linha de 1000 objetos, 70 milhões de registros): a reprodução abre em 0,6 s, contra 4,6 s para montar o rastro todo, e de Simular até a reprodução vai de 21,9 s para 10,8 s (4 replicações). O trânsito visual de cada peça passa a vir dos seus primeiros 16 intervalos, não da vida toda.

## [0.2.0-dev.55] - 2026-11-30

### Alterado
- UTSim 3D: Simular grava a replicação 0 e monta a reprodução numa thread ao lado das replicações, no mesmo job. Antes, a replicação 0 era gravada de novo depois delas, com a janela esperando. Medido em release no teste `simular_with_the_playback_beside_the_run` (4 replicações, linha de 1000 objetos, 20 mil peças): do clique até a reprodução, de 22,6 s para 13,9 s. A tela é a mesma; se a gravação ao lado falhar, a reprodução é gravada depois, como antes. Na montagem, a passada própria da reprodução sobre o rastro (as peças criadas e perdidas em cada origem) e a dos operadores da ponte correm ao lado do índice da cena.

## [0.2.0-dev.54] - 2026-11-27

### Novo
- Camada **Ambiental** da reprodução no UTSim 3D (fase AM13 do UTSim Ambiental), na chave "Ambiental" do painel Simular quando o modelo tem bloco ambiental: brilho no piso na cor da energia de cada máquina, coluna translúcida com a potência no instante, contorno nas peças que vão para o refugo com o cartão da mochila ao clicar, e o medidor da fábrica no canto (potência no instante, pico da curva, janela de pico da tarifa). A conta é a do UTSim Ambiental (`utsim-ambiental-core`, `camada3d`): a potência mostrada é a da curva de carga do app no mesmo instante. Exemplo `examples/linha_verde.ron`.

### Alterado
- Usa a família pela tag v0.2.1 (métricas ambientais por nó no relatório).
- A ponte do Godot usa o núcleo do UTSim Ambiental (`utsim-ambiental-core`, pelo commit no Cargo.toml).

## [0.2.0-dev.53] - 2026-11-27

### Novo
- Aba **Ambiental** do nó (família 0.2.0): liga o bloco ambiental e edita a etapa e a potência em cada grupo de estado (produzindo, preparando, esperando, parada, fora de turno); o mesmo dado que o UTSim Ambiental edita. Depois de uma rodada, a aba mostra a energia do nó, a parte sem valor agregado e a energia por peça. "Abrir no UTSim Ambiental" abre o app no nó, como os de Qualidade e Segurança.

## [0.2.0-dev.52] - 2026-11-25

### Alterado
- Repositório próprio, separado do monorepo da família UTSim; usa a família pela tag v0.1.0.
