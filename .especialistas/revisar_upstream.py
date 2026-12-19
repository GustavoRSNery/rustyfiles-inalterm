#!/usr/bin/env python3
"""Relatorio automatico de triagem de seguranca entre duas versoes do upstream. SOMENTE LEITURA (usa so `git diff`/`git show`).
Uso: python -I revisar_upstream.py --repo <pasta> --base <ref-revisado> --novo <ref-novo> --saida relatorio.md
Nao substitui a revisao humana/agente: separa o que precisa de olhar. Nunca compila nem executa codigo do repositorio."""
import argparse, json, re, subprocess, sys, urllib.request, os

PERIGOSAS = ["CreateRemoteThread", "WriteProcessMemory", "VirtualAllocEx", "CryptUnprotectData", "URLDownloadToFile", "CreateServiceW",
             "SetWindowsHookEx", "ReadProcessMemory", "CredRead", "keylog", "xmrig", "stratum+", "mshta", "regsvr32", "powershell -",
             "Command::new", "include_bytes!", "libloading", "LoadLibrary", "schtasks", "RegSetValue", "reg add", "Invoke-Expression", "iex ("]
BINARIOS = (b"MZ", b"\x7fELF", b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\x00asm")
EXT_SUSPEITAS = (".exe", ".dll", ".so", ".dylib", ".node", ".wasm", ".jar", ".msi", ".ps1", ".bat", ".cmd", ".vbs", ".sh", ".bin", ".zip", ".7z", ".rar")
SENSIVEIS = re.compile(r"(^|/)(build\.rs|Cargo\.toml|Cargo\.lock|addons\.json|themes\.json|\.github/workflows/.*|vendor/.*|.*installer.*\.rs|.*updater.*\.rs|rf-elevate/.*|rf-startup/.*)$")

def git(repo, *a, texto=True):
    r = subprocess.run(["git", "-C", repo, *a], capture_output=True)
    if r.returncode: raise SystemExit(f"git {' '.join(a)}: {r.stderr.decode(errors='replace')[:300]}")
    return r.stdout.decode("utf-8", "replace") if texto else r.stdout

def pacotes(repo, ref):
    try: t = git(repo, "show", f"{ref}:Cargo.lock")
    except SystemExit: return {}
    out = {}
    for b in t.split("[[package]]"):
        n = re.search(r'name = "([^"]+)"', b); v = re.search(r'version = "([^"]+)"', b); s = re.search(r'source = "([^"]+)"', b)
        if n and v: out[(n.group(1), v.group(1))] = s.group(1) if s else "local"
    return out

def osv(lista):
    if not lista: return {}
    achados = {}
    for i in range(0, len(lista), 500):
        parte = lista[i:i+500]
        corpo = json.dumps({"queries": [{"package": {"name": n, "ecosystem": "crates.io"}, "version": v} for n, v in parte]}).encode()
        try:
            r = urllib.request.urlopen(urllib.request.Request("https://api.osv.dev/v1/querybatch", corpo, {"Content-Type": "application/json"}), timeout=60)
            for (n, v), res in zip(parte, json.load(r)["results"]):
                ids = [x["id"] for x in res.get("vulns", [])]
                if ids: achados[(n, v)] = ids
        except Exception as e:
            achados[("(consulta OSV falhou)", str(e)[:80])] = []
    return achados

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", default="."); ap.add_argument("--base", required=True); ap.add_argument("--novo", required=True)
    ap.add_argument("--dominios", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "dominios_conhecidos.txt"))
    ap.add_argument("--saida", default="relatorio-revisao.md")
    a = ap.parse_args()
    L = [f"# Triagem de seguranca: {a.base} -> {a.novo}", "", "Gerado por `revisar_upstream.py` (somente leitura). **Isto e triagem, nao aprovacao.**", ""]
    nomes = git(a.repo, "diff", "--name-status", f"{a.base}..{a.novo}").splitlines()
    L += [f"## 1. Tamanho da mudanca", f"- {len(nomes)} arquivos alterados", ""]
    bloqueios = []
    # 2 arquivos sensiveis e binarios
    sens, bins = [], []
    for linha in nomes:
        partes = linha.split("\t"); st, cam = partes[0], partes[-1]
        if SENSIVEIS.search(cam): sens.append(f"{st} {cam}")
        if st.startswith("A") or st.startswith("M"):
            if cam.lower().endswith(EXT_SUSPEITAS): bins.append(f"{st} {cam} (extensao suspeita)")
            else:
                head = git(a.repo, "show", f"{a.novo}:{cam}", texto=False)[:8]
                if head.startswith(BINARIOS): bins.append(f"{st} {cam} (cabecalho de executavel)")
    L += ["## 2. Arquivos sensiveis tocados (build.rs, Cargo, CI, vendor, instalador, updater, catalogo)", *([f"- {x}" for x in sens] or ["- nenhum"]), ""]
    L += ["## 3. Binarios ou executaveis adicionados/alterados", *([f"- {x}" for x in bins] or ["- nenhum"]), ""]
    if bins: bloqueios.append("binario/executavel no diff")
    # 4 linhas adicionadas
    diff = git(a.repo, "diff", "-U0", f"{a.base}..{a.novo}", "--", "*.rs", "*.toml", "*.json", "*.yml", "*.yaml", "*.js", "*.py", "*.ps1", "*.md")
    arq, add = None, {}
    for ln in diff.splitlines():
        if ln.startswith("+++ b/"): arq = ln[6:]
        elif ln.startswith("+") and not ln.startswith("+++") and arq: add.setdefault(arq, []).append(ln[1:])
    conhecidos = set(x.strip().lower() for x in open(a.dominios, encoding="utf-8") if x.strip() and not x.startswith("#")) if os.path.exists(a.dominios) else set()
    novos, perig = {}, {}
    for arq, ls in add.items():
        for l in ls:
            for h in ([] if arq.endswith(".md") else re.findall(r"https?://([A-Za-z0-9.-]+)", l)):
                h = h.lower()
                if not any(h == c or h.endswith("." + c) for c in conhecidos): novos.setdefault(h, set()).add(arq)
            for p in PERIGOSAS:
                if p.lower() in l.lower(): perig.setdefault(p, set()).add(arq)
    L += ["## 4. Dominios novos nas linhas adicionadas (fora de dominios_conhecidos.txt)", *([f"- `{h}` em {', '.join(sorted(f))[:200]}" for h, f in sorted(novos.items())] or ["- nenhum"]), ""]
    L += ["## 5. APIs e padroes sensiveis em linhas adicionadas", *([f"- `{p}` em {', '.join(sorted(f))[:200]}" for p, f in sorted(perig.items())] or ["- nenhum"]), ""]
    if novos: bloqueios.append("dominios novos")
    # 6 dependencias
    antes, depois = pacotes(a.repo, a.base), pacotes(a.repo, a.novo)
    novos_p = sorted(set(depois) - set(antes)); rem = sorted(set(antes) - set(depois))
    git_src = [(k, v) for k, v in depois.items() if v.startswith("git+") and antes.get(k) != v]
    L += ["## 6. Dependencias (Cargo.lock)", f"- adicionadas/alteradas: {len(novos_p)}; removidas: {len(rem)}",
          *([f"- NOVA FONTE GIT: {k[0]} {k[1]} -> {v}" for k, v in git_src]),
          *([f"  - {n} {v}" for n, v in novos_p[:200]])]
    if git_src: bloqueios.append("dependencia por git nova ou alterada")
    vul = osv([k for k in novos_p if depois[k].startswith("registry")])
    L += ["", "### Consulta OSV (crates.io) das versoes novas",
          *([f"- {n} {v}: {', '.join(i)}" for (n, v), i in sorted(vul.items())] or ["- sem avisos"])]
    if any(i.startswith("MAL-") for ids in vul.values() for i in ids): bloqueios.append("OSV: pacote malicioso (MAL-)")
    L += [""]
    L += ["## 7. Bloqueios automaticos", *([f"- {b}" for b in bloqueios] or ["- nenhum (mesmo assim a revisao humana/agente e obrigatoria)"]), "",
          "## 8. Proximo passo", "Seguir `PROCESSO-REVISAO.md`: historia e saude, dependencias, codigo, pipeline, site, reputacao, e rodar `verificar_invariantes.py` na arvore mesclada."]
    open(a.saida, "w", encoding="utf-8").write("\n".join(L) + "\n")
    print(f"relatorio em {a.saida}; bloqueios: {bloqueios or 'nenhum'}")
    sys.exit(2 if bloqueios else 0)
main()
