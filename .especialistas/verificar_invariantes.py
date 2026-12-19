#!/usr/bin/env python3
"""Confere se as correcoes de seguranca do fork continuam no codigo. Uso: python -I verificar_invariantes.py [pasta-do-repo]
Le arquivos de texto; nao executa nada do repositorio. Sai com codigo 1 se algo faltar."""
import json, os, sys
raiz = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else ".")
cfg = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "invariantes.json"), encoding="utf-8"))
falhas = []
def ler(rel):
    with open(os.path.join(raiz, rel), encoding="utf-8", errors="replace", newline="") as f:
        return f.read().replace("\r\n", "\n")
for r in cfg["regras"]:
    try:
        t = ler(r["arquivo"])
    except OSError:
        falhas.append(f'{r["arquivo"]}: arquivo ausente ({r["motivo"]})'); continue
    if "contem" in r and r["contem"] not in t:
        falhas.append(f'{r["arquivo"]}: falta a correcao "{r["contem"][:60]}..." ({r["motivo"]})')
    if "nao_contem" in r and r["nao_contem"] in t:
        falhas.append(f'{r["arquivo"]}: voltou "{r["nao_contem"]}" ({r["motivo"]})')
try:
    if not os.path.exists(os.path.join(raiz, "addons.json")): raise FileNotFoundError
    ids = {a["id"] for a in json.loads(ler("addons.json"))["addons"]}
    extra = ids - set(cfg["addons_permitidos"])
    if extra:
        falhas.append(f"addons.json lista add-ons nao revisados: {sorted(extra)}")
except FileNotFoundError:
    pass
except Exception as e:
    falhas.append(f"addons.json ilegivel: {e}")
if falhas:
    print("FALHOU: o fork perdeu garantias de seguranca:")
    for f in falhas: print(" -", f)
    sys.exit(1)
print(f"OK: {len(cfg['regras'])} garantias presentes, add-ons permitidos: {cfg['addons_permitidos']}")
