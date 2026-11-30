# Changelog

As mudanças deste repositório ficam registradas aqui. O histórico de antes da separação
(2026-11-25) está no CHANGELOG.md da família.

## [Não lançado]

### Novo
- Aba **Ambiental** do nó (família 0.2.0): liga o bloco ambiental e edita a etapa e a potência em cada grupo de estado (produzindo, preparando, esperando, parada, fora de turno); o mesmo dado que o UTSim Ambiental edita. Depois de uma rodada, a aba mostra a energia do nó, a parte sem valor agregado e a energia por peça. "Abrir no UTSim Ambiental" abre o app no nó, como os de Qualidade e Segurança.
- Camada **Ambiental** da reprodução no UTSim 3D (fase AM13 do UTSim Ambiental), na chave "Ambiental" do painel Simular quando o modelo tem bloco ambiental: brilho no piso na cor da energia de cada máquina, coluna translúcida com a potência no instante, contorno nas peças que vão para o refugo com o cartão da mochila ao clicar, e o medidor da fábrica no canto (potência no instante, pico da curva, janela de pico da tarifa). A conta é a do UTSim Ambiental (`utsim-ambiental-core`, `camada3d`): a potência mostrada é a da curva de carga do app no mesmo instante. Exemplo `examples/linha_verde.ron`.

### Alterado
- UTSim 3D: um rastro longo abre sob demanda. A reprodução abre com a cena dos primeiros dois milhões de registros (`Scene::build_head` da família v0.3.1) e a do rastro todo é montada numa thread; quando fica pronta, toma o lugar da primeira sem montar a cena de novo, com os mesmos quadros. Enquanto isso, o relógio não passa de onde a primeira responde igual ao rastro todo, e a barra de estado avisa. Medido em release (linha de 1000 objetos, 70 milhões de registros): a reprodução abre em 0,6 s, contra 4,6 s para montar o rastro todo, e de Simular até a reprodução vai de 21,9 s para 10,8 s (4 replicações). O trânsito visual de cada peça passa a vir dos seus primeiros 16 intervalos, não da vida toda.
- Usa a família pela tag v0.3.1, e o núcleo do UTSim Ambiental pelo commit que passa para ela.
- UTSim 3D: Simular grava a replicação 0 e monta a reprodução numa thread ao lado das replicações, no mesmo job. Antes, a replicação 0 era gravada de novo depois delas, com a janela esperando. Medido em release no teste `simular_with_the_playback_beside_the_run` (4 replicações, linha de 1000 objetos, 20 mil peças): do clique até a reprodução, de 22,6 s para 13,9 s. A tela é a mesma; se a gravação ao lado falhar, a reprodução é gravada depois, como antes. Na montagem, a passada própria da reprodução sobre o rastro (as peças criadas e perdidas em cada origem) e a dos operadores da ponte correm ao lado do índice da cena.
- Usa a família pela tag v0.2.1 (métricas ambientais por nó no relatório).
- A ponte do Godot usa o núcleo do UTSim Ambiental (`utsim-ambiental-core`, pelo commit no Cargo.toml).
- Repositório próprio, separado do monorepo da família UTSim; usa a família pela tag v0.1.0.
