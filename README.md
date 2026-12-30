<p align="center">
  <img src="ui/sipsak-logo.png" alt="Şipşak logosu" width="96" height="96" />
</p>

<h1 align="center">Şipşak</h1>

<p align="center">
  Windows için hafif, hızlı ve tarayıcı eklentili video, ses ve GIF indirici.<br/>
  <strong>Tauri v2 &amp; Rust</strong> · <strong>yt-dlp</strong> · <strong>FFmpeg</strong>
</p>

<p align="center">
  <strong>Türkçe</strong> · <a href="README.en.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/Kenishii0/Sipsak/releases/latest"><img src="https://img.shields.io/github/v/release/Kenishii0/Sipsak?label=s%C3%BCr%C3%BCm&amp;color=6e1420" alt="Son sürüm" /></a>
  <a href="https://github.com/Kenishii0/Sipsak/releases"><img src="https://img.shields.io/github/downloads/Kenishii0/Sipsak/total?label=indirme&amp;color=12804a" alt="Toplam indirme" /></a>
  <a href="https://www.virustotal.com/gui/file/24f4e94ba1abe2a3630b570bae0ca1540f9bec8ecf9fcb79106a1a95fdb31585"><img src="https://img.shields.io/badge/VirusTotal-1%2F66%20(false%20positive)-12804a?logo=virustotal&amp;logoColor=white" alt="VirusTotal" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6?logo=windows&amp;logoColor=white" alt="Windows" />
  <img src="https://img.shields.io/badge/Tauri%20v2-Rust-24C8DB?logo=tauri&amp;logoColor=white" alt="Tauri v2 &amp; Rust" />
  <img src="https://img.shields.io/badge/dil-TR%20%7C%20EN-5b6673" alt="TR | EN" />
</p>

<p align="center">
  <a href="https://github.com/Kenishii0/Sipsak/releases/latest"><strong>Son Sürümü İndir (.exe)</strong></a>
  &nbsp;·&nbsp;
  <a href="https://YagliAyran.github.io/Sipsak/"><strong>Tanıtım Sitesi</strong></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Kenishii0/Sipsak/issues"><strong>Hata Bildir</strong></a>
</p>

---

<!--
Ekran görüntülerini docs/assets/ klasörüne ekledikten sonra aşağıdaki yorum işaretlerini kaldır:

<p align="center">
  <img src="docs/assets/demo.gif" alt="Şipşak kullanım demosu" width="820" />
</p>
<p align="center">
  <img src="docs/assets/screenshot-dark.png" alt="Koyu tema" width="49%" />
  <img src="docs/assets/extension.png" alt="Tarayıcı eklentisi" width="49%" />
</p>
-->

> **Şeffaflık notu:** Bu projenin kodlarının yaklaşık %99'u yapay zekâ (AI) yardımıyla yazılmıştır. Özellik kararları, testler ve günlük kullanım tarafımdan yürütülmektedir. Bir hata görürsen veya daha temiz bir çözümün varsa [Issues](https://github.com/Kenishii0/Sipsak/issues) / Pull Request üzerinden yazabilirsin.

## Özellikler

| Alan | Detay |
| --- | --- |
| **Desteklenen siteler** | YouTube (videolar &amp; Shorts), TikTok, Instagram, X, Reddit ve HTML5 video oynatan siteler |
| **Format &amp; seçenekler** | **Video (MP4)** (4K'ya kadar kalite ve FPS), **Ses (MP3)**, **GIF**, kırpma ve altyazı |
| **Akıllı sıkıştırma** | `H.264` / `H.265` sıkıştırma — CRF ve 2 geçişli hedef MB seçimi + canlı tahmin |
| **Kuyruk &amp; kütüphane** | Canlı önizleme, duraklat / devam et / iptal / tekrar dene desteği ve yerleşik **Geçmiş** sekmesi |
| **Tarayıcı eklentisi** | Site içi indirme butonları, site bazlı aç/kapat, bağlantı durumu, canlı yüzde/hız/kalan süre ve görünüm/blur ayarları |
| **Tema &amp; ergonomi** | 8 hazır tema + özel renk seçimi, TR/EN arayüz, sistem tepsisi ve Windows başlangıcında gizli açılma |
| **Kurulum &amp; bakım** | Otomatik `yt-dlp` / `ffmpeg` (opsiyonel `deno`) kurulumu, uygulama içi güncelleme ve ilk açılışta VP9/AV1/HEVC + oynatıcı kontrolü |

## Kurulum

### Masaüstü uygulaması
1. [Releases](https://github.com/Kenishii0/Sipsak/releases/latest) sayfasından en güncel `.exe` kurulum dosyasını indirip çalıştır.
2. İlk açılış sihirbazı **dil**, **tarayıcı eklentisi klasörü** ve **kodek/oynatıcı** kontrolünü adım adım tamamlar.

### Tarayıcı eklentisi

**Chrome, Edge, Opera, Opera GX, Brave, Vivaldi:**
1. Uygulamadaki **Tarayıcı eklentisi** sekmesinden eklenti klasör yolunu kopyala.
2. Tarayıcında uzantılar sayfasını aç (`chrome://extensions`, `edge://extensions`, `opera://extensions`, `brave://extensions` veya `vivaldi://extensions`).
3. Sağ üstten **Geliştirici modu**nu aç.
4. **Paketlenmemiş öğe yükle**ye basıp kopyaladığın klasörü seç.

**Firefox:**
1. Adres çubuğuna `about:debugging#/runtime/this-firefox` yaz.
2. **Geçici eklenti yükle**ye basıp klasördeki `manifest.json` dosyasını seç.
   *(Firefox kapanınca geçici eklenti kaldırılır; yeniden açıldığında tekrar yüklenmesi gerekir.)*

## Güvenlik &amp; Doğrulama

Kurulum dosyası henüz ücretli kod imzalama sertifikasıyla imzalanmadığı için her sürümün **SHA-256** özeti ve resmi **VirusTotal** raporu [Releases](https://github.com/Kenishii0/Sipsak/releases/latest) sayfasında paylaşılır.

* **Son taranan sürüm (`v1.12.50` — `Sipsak-win-Setup.exe`):**
  * **SHA-256:** `24f4e94ba1abe2a3630b570bae0ca1540f9bec8ecf9fcb79106a1a95fdb31585`
  * **VirusTotal:** [1/66](https://www.virustotal.com/gui/file/24f4e94ba1abe2a3630b570bae0ca1540f9bec8ecf9fcb79106a1a95fdb31585) — İmzalanmamış NSIS kurulum dosyası ve gömülü `yt-dlp`/`ffmpeg` nedeniyle muhtemel yanlış pozitif (false positive).

## Sık Sorulan Sorular

<details>
<summary><strong>Windows SmartScreen "Bilgisayarınız korundu" uyarısı veriyor</strong></summary>

Kurulum dosyası henüz ücretli kod imzalama sertifikasıyla imzalanmadığı için Windows bu uyarıyı gösterebilir. Dosyayı yalnızca bu deponun [Releases](https://github.com/Kenishii0/Sipsak/releases/latest) sayfasından indirdiysen **SHA-256** / **VirusTotal** raporunu kontrol edip **Ek bilgi → Yine de çalıştır** diyerek devam edebilirsin.
</details>

<details>
<summary><strong>Video iniyor ama sadece ses çalıyor veya 4K açılmıyor</strong></summary>

Özellikle sade / LTSC Windows kurulumlarında **VP9**, **AV1** veya **HEVC** uzantıları kurulu olmayabilir. İlk kurulum sihirbazındaki kodek kontrolünden eksik uzantıları tamamlayabilir, kaliteyi **H.264** seçebilir veya videoları **VLC / mpv / MPC-HC / PotPlayer** ile oynatabilirsin.
</details>

<details>
<summary><strong>Tarayıcı eklentisinde "Bağlı" durumu görünmüyor</strong></summary>

Şipşak masaüstü uygulamasının arka planda (veya sistem tepsisinde) açık olduğundan emin ol. Eklenti, yerel bağlantı üzerinden masaüstü uygulamayla haberleşir.
</details>

## Kaynaktan Derleme

Gereksinimler: **Rust**, **Node.js / Tauri CLI** ve `resources/bin/` altında `yt-dlp.exe`, `ffmpeg.exe`, `ffprobe.exe`.

```powershell
git clone [https://github.com/Kenishii0/Sipsak.git](https://github.com/YagliAyran/Sipsak.git)
cd Sipsak

# Geliştirme modunda çalıştır
cargo tauri dev

# Release kurulum paketini (NSIS) oluştur
cargo tauri build
```

---

<p align="center">
  Sorun veya önerin olursa <a href="https://github.com/Kenishii0/Sipsak/issues">Issues</a> bölümünden yazabilirsin.
</p>
