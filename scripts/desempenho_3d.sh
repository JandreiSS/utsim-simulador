#!/usr/bin/env bash
# Desempenho do UTSim 3D com modelos grandes: gera modelos sintéticos de 100 e 500 objetos
# (utsim gerar-modelo) e roda godot/roteiros/d1_desempenho.json, que mede abrir, editar,
# desfazer, simular e tocar, com as partes de cada reconstrução da cena ([tempos]).
# A ponte é compilada otimizada (--release), como no pacote. Sem janela por padrão (só o custo da CPU). Com JANELA=1 abre uma janela fora da tela
# (--position 3900,60), para medir também o desenho.
#
# Uso: scripts/desempenho_3d.sh [itens]   (padrão: 5000 itens por modelo)
set -u
cd "$(dirname "$0")/.." || exit 1
ITENS="${1:-5000}"
bash scripts/godot.sh --release || exit 1
GODOT_BIN="${GODOT:-}"
[ -n "$GODOT_BIN" ] || GODOT_BIN="$(command -v godot 2>/dev/null || true)"
[ -n "$GODOT_BIN" ] ||
    GODOT_BIN="$(find "$HOME/Documents" -maxdepth 2 -name 'Godot_v4.7*_console.exe' 2>/dev/null | sort | tail -n 1)"
[ -n "$GODOT_BIN" ] || { echo "Godot não encontrado: defina GODOT" >&2; exit 1; }
UTSIM_PREFERENCIAS="$(mktemp -d)/utsim3d.json"
export UTSIM_PREFERENCIAS
PASTA="$(mktemp -d)"
for n in 100 500; do
    cargo run -q --release -p utsim-cli -- gerar-modelo --objetos "$n" --tipo linha \
        --itens "$ITENS" --saida "$PASTA/linha_$n.ron" || exit 1
done
ROTEIRO="$(cd godot/roteiros && pwd -W 2>/dev/null || pwd)/d1_desempenho.json"
SAIDA_W="$(cd "$PASTA" && pwd -W 2>/dev/null || pwd)"
if [ "${JANELA:-0}" = "1" ]; then
    MODO=(--position 3900,60 --resolution 1600x900)
else
    MODO=(--headless)
fi
"$GODOT_BIN" "${MODO[@]}" --path godot -- "--utsim-roteiro=$ROTEIRO" "--utsim-capturas=$SAIDA_W" 2>&1 |
    grep -E "\[roteiro\] (tempo|medida|roteiro)|\[tempos\]|ERROR|FALHOU"
STATUS=${PIPESTATUS[0]}
rm -rf "$PASTA"
exit "$STATUS"
