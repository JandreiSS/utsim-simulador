# Exemplo do gêmeo digital

| Arquivo | O que é |
|---|---|
| `linha.ron` | o modelo do gêmeo: chegadas a cada 1,0 em média e uma máquina com ciclo médio de 0,6 |
| `linha.gemeo.ron` | o arquivo do gêmeo: que sensor fala de que objeto (leitura por OPC UA da emulação) |
| `linha_real.ron` | a "fábrica" do exemplo: a mesma linha com a máquina mais lenta (ciclo médio de 0,85) |
| `gravacoes/` | uma sessão gravada dessa fábrica, 1200 unidades lidas a cada 1 (uma unidade, um segundo) |
| `espelho-exemplo.json` | o estado da fábrica no fim da gravação, como o UTSim 3D lê (escrito pelos testes do `utsim-twin`) |

Com a fábrica emulada (rede local):

```bash
utsim emular examples/gemeo/linha_real.ron --velocidade 50
utsim gemeo examples/gemeo/linha.ron --painel 8080 --espelho estado.json
```

Sem fábrica e sem rede, a gravação passada 10 vezes mais rápido que aconteceu:

```bash
utsim gemeo reproduzir examples/gemeo/gravacoes --velocidade 10 --espelho estado.json
```

A gravação sai sempre igual (planta sem aquecimento, relógio fixo):

```bash
cargo run -p utsim-twin --example gravar_exemplo -- \
    examples/gemeo/linha_real.ron examples/gemeo/linha.gemeo.ron examples/gemeo/gravacoes --ate 1200 --dt 1
```
