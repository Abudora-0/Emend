<p align="center">
  <img src="../../src-tauri/icons/icon.png" width="96" alt="Emend">
</p>

<h1 align="center">Emend</h1>

<p align="center">Windows 上的离线游戏存档编辑器。</p>

<p align="center">
  <a href="https://emend-theta.vercel.app">网站</a> |
  <a href="https://emend-theta.vercel.app/download">下载</a> |
  <a href="https://emend-theta.vercel.app/docs">使用指南</a>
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
  <b>简体中文</b> |
  <a href="README.ar.md">العربية</a> |
  <a href="README.fr.md">Français</a> |
  <a href="README.pt-BR.md">Português</a>
</p>

Emend 能打开 Ren'Py、RPG Maker MV/MZ、Unity 和 JSON 存档，列出所有变量，让你修改想改的部分。

## 能做什么

- Classic 是简单的表格，Smart 按金钱、好感、进度和物品分组。
- Dowse 比较两个存档，找出发生变化的变量。
- 每次写入前都会备份。
- 为 Ren'Py 游戏提供实验性的攻略提示，显示每个选项的影响。

## 工作原理

<p align="center">
  <img src="../../docs/how-it-works.svg" alt="Emend: 工作原理">
</p>

1. 你打开存档并修改数值，此时文件还没有改动。
2. 确认后，Emend 创建还原点，只修改这些数值。
3. 然后重新读取文件。如果有其他内容变了，就恢复原文件。

## 安装

[下载安装程序并运行](https://emend-theta.vercel.app/download)。安装程序没有代码签名，首次运行时 Windows SmartScreen 可能会提示。请选择**更多信息**，再选择**仍要运行**。

## 更多

- 这是简短版本。完整说明和编译方法请看[英文 README](../../README.md)。
- 欢迎报告问题和提出建议：[CONTRIBUTING](../../CONTRIBUTING.md)
- 许可证：[MIT](../../LICENSE)
