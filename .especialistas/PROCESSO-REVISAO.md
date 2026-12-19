# Processo de revisão de uma versão nova do upstream

Regra de ouro: **nada do autor chega aos nossos usuários sem passar por este processo**, e nenhuma versão nova pode desfazer as correções de segurança do fork.

## Linhas de código
- `main`: acompanha o upstream; guarda só documentação e o catálogo `addons.json` (que o programa lê).
- `ajustes-especialistas`: linha oficial do fork = upstream revisado + nossas correções. Protegida: só recebe mudança por pull request.
- `revisao/<tag>`: branch temporária criada por `nova_versao.py` para cada versão nova do autor.
- Tag `vX.Y.Z-especialistas.N`: única coisa que pode virar release nosso.

## Passo a passo
1. **Trazer a versão nova:** `python -I .especialistas/nova_versao.py` num clone completo do fork (não raso). Cria `revisao/<tag>`, faz o merge, roda as duas verificações automáticas e abre um PR com o relatório. Não compila, não publica e não mescla.
2. **Verificação das garantias** (`verificar_invariantes.py`, automática): confere que cada correção listada em `invariantes.json` continua no código e que o `addons.json` só lista add-ons revisados. Se falhar, a versão não é liberada: restaurar a correção no PR e rodar de novo.
3. **Triagem automática** (`revisar_upstream.py`): arquivos sensíveis tocados, executáveis ou binários novos, domínios novos, APIs sensíveis nas linhas adicionadas, dependências novas (inclusive fonte git) com consulta OSV. Bloqueios automáticos exigem explicação por escrito antes de seguir.
4. **Revisão de segurança (humana ou por agente independente), repetindo a auditoria de 18/12/2026**, sobre o que mudou:
   1. Histórico e saúde: quem commitou, mudança de dono, avisos de segurança novos, issues de antivírus ou site falso.
   2. Dependências: `Cargo.lock` novo contra OSV (procurar `MAL-`), nomes parecidos com crates conhecidas (typosquatting), `build.rs` e proc-macros novos, dependências por git (conferir cada commit e a conta dona).
   3. Código: rede (destinos novos), processos e shell, registro e persistência, credenciais, extração de arquivos (zip-slip), `unsafe`, desserialização, injeção de DLL, ofuscação, binários dentro do repositório. Ler o diff inteiro dos arquivos sensíveis: instalador, atualizador, `addons`, `rf-elevate`, `rf-startup`, `rf-launcher`.
   4. Pipeline do autor: workflows novos, ações sem pin, mudança em assinatura.
   5. Padrão "xz": blobs binários de teste mais script que os extrai, release que difere do git, IFUNC. Comparar o artefato do release do autor com o nosso build (imports, seções, tamanhos).
   6. Reputação: busca por incidentes na versão.
   7. Add-ons: se um add-on mudou de versão, repetir 4.3 a 4.5 nele antes de atualizar o sha256 no `addons.json`.
5. **Aprovação:** o PR só é mesclado com a conclusão da revisão registrada no próprio PR (o que foi lido, o que não foi verificado). Quem revisa não pode ser quem integrou.
6. **Build e release nossos:** `cargo build --release --locked` a partir da tag nossa, conferir imports e hash contra o build anterior, publicar o release no nosso fork. Só então o programa enxerga a versão nova (a fonte de atualização é este fork).
7. Atualizar `ultima_revisada.txt` com a tag revisada.

## Atualização automática
O programa já consulta apenas este fork. Por isso, **quando existir o passo 6 funcionando** (build próprio, assinatura da empresa e release publicado só após aprovação), `auto_update` pode voltar a `true` por padrão: o que o usuário baixa passa a ser sempre uma versão revisada por nós. Hoje o passo 6 ainda não existe como esteira, então `auto_update` continua desligado. Ao ligar, mudar também a regra correspondente em `invariantes.json`.

## Add-ons
O `addons.json` é a lista de add-ons permitidos, com sha256. Um add-on novo ou uma versão nova só entra por PR depois do passo 4.7. O programa não baixa nada que não esteja nesse arquivo e recusa http.
