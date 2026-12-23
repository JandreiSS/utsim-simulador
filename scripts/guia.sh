#!/usr/bin/env bash
# Gera o guia de uso: segue os passos dele no UTSim 3D (janela fora da tela), tira as
# capturas, marca os números e monta o HTML (um arquivo só) e o PDF, com o exemplo ao lado.
# Antes: bash scripts/godot.sh. Uso: scripts/guia.sh <pasta de saída>
set -euo pipefail
cd "$(dirname "$0")/.."
SAIDA="$(cygpath -m "$1")"
GUIA=docs/guias/primeira-linha
NOME=guia-da-primeira-linha-ao-relatorio
TRAB="$SAIDA/minha-linha"
[ -e "$TRAB" ] && { echo "já existe $TRAB: apague ou mude de lugar"; exit 1; }
: "${GODOT_BIN:=$(ls "$USERPROFILE"/Documents/Godot_v4.7*/Godot_v4.7*_console.exe | head -1)}"
mkdir -p "$TRAB" "$SAIDA/exemplos" "$GUIA/imagens"
trap 'rm -rf "$TRAB"' EXIT
UTSIM_PREFERENCIAS="$TRAB/preferencias.json" "$GODOT_BIN" --path godot --resolution 1600x900 --position 3900,60 \
  -- --utsim-roteiro="$(cygpath -m "$PWD")/godot/roteiros/g4_guia_primeira_linha.json" --utsim-capturas="$TRAB" \
  > "$SAIDA/guia.log" 2>&1 || { tail -5 "$SAIDA/guia.log"; exit 1; }
rm -f "$SAIDA/guia.log"
pdftoppm -r 110 -f 3 -l 3 -png "$TRAB/primeira_linha_relatorio.pdf" "$TRAB/resumo" 2>/dev/null
python scripts/guia_imagens.py "$TRAB" "$GUIA" "$SAIDA/$NOME.html"
cp "$GUIA/primeira_linha.ron" "$SAIDA/exemplos/"
cp "$TRAB/primeira_linha_relatorio.pdf" "$SAIDA/exemplos/relatorio-pronto.pdf"
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/html-para-pdf.ps1 "$SAIDA/$NOME.html" "$SAIDA/$NOME.pdf"
echo "Pronto em $SAIDA"
