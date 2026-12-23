#!/usr/bin/env python3
"""Gera crates/utsim-godot/creditos.json, as bibliotecas Rust do UTSim 3D na janela Créditos.

    python scripts/creditos.py             grava a lista
    python scripts/creditos.py --conferir  só diz se está em dia (saída 3: velha)

Usa o `creditos.py` da família (na pasta de onde o cargo lê `utsim-ui-tema`) e acerta o que
ele deixa para conferir à mão: tira as crates do UTSim que vêm de outro repositório e põe o
texto da licença quando o pacote o traz com um nome de licença que o script não conhece, ou
quando outro pacote já baixado traz o texto padrão. Sem internet.
"""

import glob
import importlib.util
import json
import os
import sys

RAIZ = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
SAIDA = os.path.join(RAIZ, "crates", "utsim-godot", "creditos.json")
ALVO = "x86_64-pc-windows-msvc"
# Pacotes do registro que trazem o texto padrão de uma licença, para os que não o trazem.
TEXTO_EM = {"MPL-2.0": ("smartstring-*", "LICENCE.md")}


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    os.chdir(RAIZ)
    import subprocess

    dados = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--offline", "--format-version", "1", "--filter-platform", ALVO],
            capture_output=True,
            encoding="utf-8",
            check=True,
        ).stdout
    )
    pacotes = {(p["name"], p["version"]): p for p in dados["packages"]}
    tema = next(p for p in dados["packages"] if p["name"] == "utsim-ui-tema")
    script = os.path.join(os.path.dirname(tema["manifest_path"]), "..", "..", "scripts", "creditos.py")
    spec = importlib.util.spec_from_file_location("creditos_familia", script)
    familia = importlib.util.module_from_spec(spec)
    sys.dont_write_bytecode = True
    spec.loader.exec_module(familia)

    lista, _ = familia.gerar("utsim-godot", ALVO)
    registro = os.path.dirname(os.path.dirname(next(
        p["manifest_path"] for p in dados["packages"] if p["name"] == "egui"
    )))
    faltam = []
    bibliotecas = []
    for b in lista["bibliotecas"]:
        if b["nome"].startswith("utsim-"):
            continue
        if not b["textos"]:
            pasta = os.path.dirname(pacotes[(b["nome"], b["versao"])]["manifest_path"])
            achado = sorted(glob.glob(os.path.join(pasta, "LICEN[CS]E*")))
            if not achado and b["licenca"] in TEXTO_EM:
                modelo, arquivo = TEXTO_EM[b["licenca"]]
                achado = sorted(glob.glob(os.path.join(registro, modelo, arquivo)))
                b["texto_padrao"] = True
            if achado:
                t = familia.ler(achado[0])
                if t not in lista["textos"]:
                    lista["textos"].append(t)
                b["textos"] = [lista["textos"].index(t)]
            else:
                faltam.append(f"{b['nome']} {b['versao']} ({b['licenca'] or 'sem licença declarada'})")
        bibliotecas.append(b)
    lista["bibliotecas"] = bibliotecas
    if faltam:
        print("FALHOU: sem o texto da licença, confira no pacote: " + ", ".join(faltam))
        return 1
    novo = json.dumps(lista, ensure_ascii=False, indent=1) + "\n"
    velho = ""
    if os.path.isfile(SAIDA):
        with open(SAIDA, encoding="utf-8") as f:
            velho = f.read()
    if novo == velho:
        print(f"créditos em dia: {len(bibliotecas)} bibliotecas")
        return 0
    if "--conferir" in sys.argv:
        print("a lista dos créditos está velha: python scripts/creditos.py")
        return 3
    with open(SAIDA, "w", encoding="utf-8", newline="\n") as f:
        f.write(novo)
    print(f"créditos gravados: {len(bibliotecas)} bibliotecas, {len(lista['textos'])} textos")
    return 0


if __name__ == "__main__":
    sys.exit(main())
