<p align="center">
  <img src="../../src-tauri/icons/icon.png" width="96" alt="Emend">
</p>

<h1 align="center">Emend</h1>

<p align="center">Un éditeur de sauvegardes hors ligne pour Windows.</p>

<p align="center">
  <a href="https://emend-theta.vercel.app">Site web</a> |
  <a href="https://emend-theta.vercel.app/download">Télécharger</a> |
  <a href="https://emend-theta.vercel.app/docs">Guide</a>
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
  <b>Français</b> |
  <a href="README.pt-BR.md">Português</a>
</p>

Emend ouvre les sauvegardes Ren'Py, RPG Maker MV/MZ, Unity et JSON, liste toutes les variables et vous laisse changer celles que vous voulez.

## Ce que ça fait

- Classic est un simple tableau. Smart regroupe par argent, cœurs, progression et objets.
- Dowse compare deux sauvegardes pour trouver la variable qui a changé.
- Une copie de secours est faite avant chaque écriture.
- Guide expérimental pour les jeux Ren'Py, qui montre l'effet de chaque choix.

## Comment ça marche

<p align="center">
  <img src="../../docs/how-it-works.svg" alt="Emend: Comment ça marche">
</p>

1. Vous ouvrez une sauvegarde et changez des valeurs. Le fichier n'est pas encore touché.
2. À la confirmation, Emend crée un point de restauration et ne change que ces valeurs.
3. Il relit ensuite le fichier. Si autre chose a changé, l'original est remis en place.

## Installation

[Téléchargez l'installateur et ouvrez-le](https://emend-theta.vercel.app/download). Le fichier n'est pas signé, donc Windows SmartScreen peut vous avertir la première fois. Choisissez **Informations complémentaires**, puis **Exécuter quand même**.

## En savoir plus

- Ceci est une version courte. Le [README en anglais](../../README.md) contient tous les détails et la compilation.
- Les signalements de bugs et les idées sont bienvenus : [CONTRIBUTING](../../CONTRIBUTING.md)
- Licence : [MIT](../../LICENSE)
