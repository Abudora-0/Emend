<p align="center">
  <img src="../../src-tauri/icons/icon.png" width="96" alt="Emend">
</p>

<h1 align="center">Emend</h1>

<p align="center">Um editor de saves para Windows que funciona offline.</p>

<p align="center">
  <a href="https://emend-theta.vercel.app">Site</a> |
  <a href="https://emend-theta.vercel.app/download">Baixar</a> |
  <a href="https://emend-theta.vercel.app/docs">Guia</a>
</p>

<p align="center">
  <img src="https://img.shields.io/github/v/release/Abudora-0/Emend?style=flat-square&color=f2d46b&labelColor=171b2b" alt="">
  <img src="https://img.shields.io/badge/license-MIT-ece8dc?style=flat-square&labelColor=171b2b" alt="">
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-7fc6f2?style=flat-square&labelColor=171b2b" alt="">
</p>

<p align="center">
  <a href="../../README.md">English</a> |
  <a href="README.ur.md">اردو</a> |
  <a href="README.hi.md">हिन्दी</a> |
  <a href="README.es.md">Español</a> |
  <a href="README.zh-CN.md">简体中文</a> |
  <a href="README.ar.md">العربية</a> |
  <a href="README.fr.md">Français</a> |
  <b>Português</b>
</p>

Emend abre saves de Ren'Py, RPG Maker MV/MZ, Unity e JSON, lista todas as variáveis e deixa você mudar as que quiser.

## O que faz

- Classic é uma tabela simples. Smart agrupa por dinheiro, corações, progresso e itens.
- Dowse compara dois saves para achar a variável que mudou.
- Faz backup antes de cada gravação.
- Guia experimental para jogos Ren'Py que mostra o que cada escolha muda.

## Como funciona

<p align="center">
  <img src="../../docs/how-it-works.svg" alt="Emend: Como funciona">
</p>

1. Você abre um save e altera valores. O arquivo ainda não é tocado.
2. Ao confirmar, o Emend cria um ponto de restauração e muda só esses valores.
3. Depois ele lê o arquivo de novo. Se algo mais mudou, o original volta.

## Instalação

[Baixe o instalador e abra](https://emend-theta.vercel.app/download). O arquivo não é assinado, então o Windows SmartScreen pode avisar na primeira vez. Escolha **Mais informações** e depois **Executar assim mesmo**.

## Mais

- Esta é uma versão curta. O [README em inglês](../../README.md) traz todos os detalhes e como compilar.
- Relatos de erros e ideias são bem-vindos: [CONTRIBUTING](../../CONTRIBUTING.md)
- Licença: [MIT](../../LICENSE)
