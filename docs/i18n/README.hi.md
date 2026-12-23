<p align="center">
  <img src="../../src-tauri/icons/icon.png" width="96" alt="Emend">
</p>

<h1 align="center">Emend</h1>

<p align="center">Windows के लिए ऑफ़लाइन सेव एडिटर।</p>

<p align="center">
  <a href="https://emend-theta.vercel.app">वेबसाइट</a> |
  <a href="https://emend-theta.vercel.app/download">डाउनलोड</a> |
  <a href="https://emend-theta.vercel.app/docs">गाइड</a>
</p>

<p align="center">
  <img src="https://img.shields.io/github/v/release/Abudora-0/Emend?style=flat-square&color=f2d46b&labelColor=171b2b" alt="">
  <img src="https://img.shields.io/badge/license-MIT-ece8dc?style=flat-square&labelColor=171b2b" alt="">
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-7fc6f2?style=flat-square&labelColor=171b2b" alt="">
</p>

<p align="center">
  <a href="../../README.md">English</a> |
  <a href="README.ur.md">اردو</a> |
  <b>हिन्दी</b> |
  <a href="README.es.md">Español</a> |
  <a href="README.zh-CN.md">简体中文</a> |
  <a href="README.ar.md">العربية</a> |
  <a href="README.fr.md">Français</a> |
  <a href="README.pt-BR.md">Português</a>
</p>

Emend गेम की सेव फ़ाइलें (Ren'Py, RPG Maker MV/MZ, Unity और JSON) खोलता है, उनके सभी वेरिएबल दिखाता है और आप जो चाहें बदल सकते हैं।

## यह क्या करता है

- Classic में सादी तालिका, या Smart में पैसे, दिल, प्रगति और आइटम के समूह।
- Dowse दो सेव की तुलना करके वह वेरिएबल ढूँढता है जो बदला।
- हर बार लिखने से पहले बैकअप बनता है।
- Ren'Py गेम के लिए प्रायोगिक walkthrough, जो हर चुनाव का असर दिखाता है।

## यह कैसे काम करता है

<p align="center">
  <img src="../../docs/how-it-works.svg" alt="Emend: यह कैसे काम करता है">
</p>

1. आप सेव खोलकर मान बदलते हैं। फ़ाइल अभी वैसी ही रहती है।
2. पुष्टि करने पर Emend एक रीस्टोर पॉइंट बनाता है और सिर्फ़ वही मान बदलता है।
3. फिर फ़ाइल दोबारा पढ़ी जाती है। अगर कुछ और बदला हो, तो मूल फ़ाइल वापस आ जाती है।

## इंस्टॉल करना

[इंस्टॉलर डाउनलोड करें और चलाएँ](https://emend-theta.vercel.app/download)। फ़ाइल पर डिजिटल हस्ताक्षर नहीं हैं, इसलिए पहली बार Windows SmartScreen चेतावनी दे सकता है। **More info** और फिर **Run anyway** चुनें।

## और जानकारी

- यह छोटा अनुवाद है। पूरी जानकारी और सोर्स से बनाने का तरीका [अंग्रेज़ी README](../../README.md) में है।
- बग रिपोर्ट और सुझावों का स्वागत है: [CONTRIBUTING](../../CONTRIBUTING.md)
- लाइसेंस: [MIT](../../LICENSE)
