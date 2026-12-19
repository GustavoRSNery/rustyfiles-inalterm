#!/usr/bin/env python3
"""Traz a versao nova do upstream para uma branch de REVISAO do fork, sem liberar nada.
Uso (dentro de um clone do fork):  python -I .especialistas/nova_versao.py [--tag vX.Y.Z]
O que faz, nesta ordem:
  1. descobre a ultima versao publicada do autor (ou usa --tag) e compara com .especialistas/ultima_revisada.txt;
  2. cria a branch revisao/<tag> a partir da linha de ajustes e faz `git merge` da tag do autor;
  3. roda verificar_invariantes.py (as correcoes de seguranca continuam la?) e revisar_upstream.py (triagem);
  4. envia a branch para o NOSSO fork e abre um pull request com o relatorio, marcado como precisa-revisao-seguranca.
NAO faz: compilar, executar codigo do repositorio, tagear, publicar release nem mesclar o PR. Isso so acontece depois da revisao
(ver PROCESSO-REVISAO.md). Push apenas para `origin` (o fork); o upstream e so lido."""
import argparse, json, os, subprocess, sys
AQUI = os.path.dirname(os.path.abspath(__file__))
CFG = json.load(open(os.path.join(AQUI, "config.json"), encoding="utf-8"))
UPSTREAM = f"https://github.com/{CFG['upstream']}.git"
LINHA = CFG["linha"]
def sh(*a, check=True, cap=True):
    r = subprocess.run(a, capture_output=cap, text=True)
    if check and r.returncode: raise SystemExit(f"falhou: {' '.join(a)}\n{(r.stderr or r.stdout)[:500]}")
    return r
def main():
    ap = argparse.ArgumentParser(); ap.add_argument("--tag"); ap.add_argument("--sem-pr", action="store_true"); a = ap.parse_args()
    origin = sh("git", "remote", "get-url", "origin").stdout.strip()
    if CFG["upstream"].split("/")[0].lower() in origin.lower().split("github.com")[-1].split("/")[1:2]: raise SystemExit("origin aponta para o autor: recuse. Use o clone do nosso fork.")
    if sh("git", "status", "--porcelain").stdout.strip(): raise SystemExit("ha alteracoes nao salvas: limpe antes")
    ultima = open(os.path.join(AQUI, "ultima_revisada.txt")).read().strip()
    tag = a.tag or json.loads(sh("gh", "api", f"repos/{CFG['upstream']}/releases/latest").stdout)["tag_name"]
    if tag == ultima: print(f"nada a fazer: {tag} ja foi revisada"); return
    r = sh("git", "remote", "get-url", "upstream", check=False)
    if r.returncode: sh("git", "remote", "add", "upstream", UPSTREAM)
    sh("git", "fetch", "--no-tags", "upstream", f"refs/tags/{tag}:refs/tags/{tag}")
    sh("git", "fetch", "--no-tags", "upstream", f"refs/tags/{ultima}:refs/tags/{ultima}", check=False)
    sh("git", "fetch", "origin", LINHA)
    ramo = f"revisao/{tag}"
    sh("git", "checkout", "-B", ramo, f"origin/{LINHA}")
    m = sh("git", "merge", "--no-edit", tag, check=False)
    conflito = m.returncode != 0
    if conflito:
        print("CONFLITO no merge: resolva a mao mantendo as correcoes do fork;\n", m.stdout[-600:])
    inv = sh("python", "-I", os.path.join(AQUI, "verificar_invariantes.py"), ".", check=False)
    print(inv.stdout)
    rel = os.path.join(AQUI, f"relatorio-{tag}.md")
    tri = sh("python", "-I", os.path.join(AQUI, "revisar_upstream.py"), "--repo", ".", "--base", ultima, "--novo", tag, "--saida", rel, check=False)
    print(tri.stdout)
    status = ["# Estado da integracao", f"- merge sem conflito: {'NAO' if conflito else 'sim'}",
              f"- invariantes de seguranca: {'OK' if inv.returncode == 0 else 'FALHOU (nao liberar)'}",
              f"- triagem: {'bloqueios automaticos, ver secao 7' if tri.returncode else 'sem bloqueios automaticos'}", "", "---", ""]
    corpo = "\n".join(status) + open(rel, encoding="utf-8").read()
    if conflito: return
    sh("git", "add", "-A"); sh("git", "-c", "user.name=Gustavo-Nery-Esp", "-c", "user.email=dev@redeespecialistas.com.br", "commit", "-m", f"Relatorio de triagem de {tag}", "--allow-empty", check=False)
    if a.sem_pr: print("sem push (--sem-pr). Relatorio:", rel); return
    sh("git", "push", "-u", "origin", ramo)
    sh("gh", "pr", "create", "--repo", origin.split("github.com/")[-1].removesuffix(".git"), "--base", LINHA, "--head", ramo,
       "--title", f"Revisao de seguranca: upstream {tag}", "--body", corpo)
    print("PR aberto. Nao mesclar antes da revisao (PROCESSO-REVISAO.md).")
main()
