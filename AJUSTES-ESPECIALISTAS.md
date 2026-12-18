# AJUSTES-ESPECIALISTAS

Projeto: **inalterm** (add-on Terminal, fork de gelenmedya/inalterm). Versão avaliada: 0.1.7 (marcada como experimental).

## Diretriz de uso (Rede Especialistas)

- **Uso somente interno.** Este fork não é distribuído a terceiros.
- **Atualização automática desligada** (`auto_update = false`, `beta_updates = false`, `addons_auto_update = false`). Nenhuma atualização vem do upstream sem revisão nossa.
- **Nenhum add-on liga automaticamente.** Só os dois escolhidos (Downloads/HyperDownload e Terminal/inalterm) são instalados, e de forma manual.
- Sem helper de administrador e sem integrações de shell ligadas por padrão.
- Plano: corrigir os itens abaixo em paralelo ao uso interno e, depois de corrigidos e revisados, **passar a usar a nossa versão** (build próprio deste fork) no lugar do binário do upstream.
- Origem da análise: auditoria estática de segurança de 18/12/2026 (versão v1.3.0, commit e8df0b4). Nenhum achado Crítico ou Alto no código do aplicativo principal; os itens são de endurecimento.

## Ajustes necessários

| Id | Gravidade | Prio | O que ajustar | Onde (upstream) |
|----|-----------|------|---------------|-----------------|
| T1 | Info | M | Rede só para `api.zed.dev` (temas) e GitHub. Tornar a busca de temas opt-in ou espelhar os temas localmente para uso interno. | `crates/inalterm` |
| T2 | Info | M | Embute `conpty.dll` e `OpenConsole.exe` do Windows Terminal; hashes batem com `VENDORED.md`, mas não foram confrontados com o pacote NuGet de origem. Conferir contra o NuGet oficial e documentar a versão. | `VENDORED.md` |
| T3 | Baixo | M | Binários sem assinatura e CI sem pin de ações por SHA. Fixar por SHA e assinar nossos builds. | `.github/workflows` |
| T4 | Info | B | Processo de sessão com pipe de ACL restrita (bom desenho). Manter e cobrir com teste de regressão. | sessão |

## Já verificado e sem problema

Sem telemetria, sem exfiltração, sem keylogger, sem strings ofuscadas, sem blobs suspeitos. Hash do zip publicado confere com o catálogo.

## Status em 18/12/2026

Todos os itens estão pendentes; nenhuma mudança de código foi feita neste fork. Em uso interno o add-on roda como está (v0.1.7, sha256 conferido com o catálogo).
