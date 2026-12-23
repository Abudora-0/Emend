<p align="center">
  <img src="../../src-tauri/icons/icon.png" width="96" alt="Emend">
</p>

<h1 align="center">Emend</h1>

<p align="center">Un editor de partidas guardadas para Windows, sin conexión.</p>

<p align="center">
  <a href="https://emend-theta.vercel.app">Sitio web</a> |
  <a href="https://emend-theta.vercel.app/download">Descargar</a> |
  <a href="https://emend-theta.vercel.app/docs">Guía</a>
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
  <b>Español</b> |
  <a href="README.zh-CN.md">简体中文</a> |
  <a href="README.ar.md">العربية</a> |
  <a href="README.fr.md">Français</a> |
  <a href="README.pt-BR.md">Português</a>
</p>

Emend abre partidas de Ren'Py, RPG Maker MV/MZ, Unity y JSON, muestra todas sus variables y te deja cambiar las que quieras.

## Qué hace

- Classic es una tabla simple. Smart agrupa por dinero, corazones, progreso y objetos.
- Dowse compara dos partidas para encontrar la variable que cambió.
- Hace una copia de seguridad antes de cada escritura.
- Guía experimental para juegos de Ren'Py que muestra qué cambia cada elección.

## Cómo funciona

<p align="center">
  <img src="../../docs/how-it-works.svg" alt="Emend: Cómo funciona">
</p>

1. Abres una partida y cambias valores. El archivo aún no se toca.
2. Al confirmar, Emend crea un punto de restauración y cambia solo esos valores.
3. Después vuelve a leer el archivo. Si cambió algo más, recupera el original.

## Instalación

[Descarga el instalador y ábrelo](https://emend-theta.vercel.app/download). El archivo no está firmado, así que Windows SmartScreen puede avisarte la primera vez. Elige **Más información** y luego **Ejecutar de todas formas**.

## Más

- Esta es una versión corta. El [README en inglés](../../README.md) tiene todos los detalles y cómo compilarlo.
- Los avisos de errores y las ideas son bienvenidos: [CONTRIBUTING](../../CONTRIBUTING.md)
- Licencia: [MIT](../../LICENSE)
