<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="src-tauri/icons/source/gitidea-wordmark-dark.svg">
    <img src="src-tauri/icons/source/gitidea-wordmark.svg" alt="GitIDEA" height="64">
  </picture>
</p>

<p align="center">
  <strong>Bildiğiniz IDE, Rust ile yeniden yazıldı — Git akışına odaklı.</strong>
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · Türkçe · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/luode0320/idea-git/releases/latest"><b>En son sürümü indir</b></a>
  · Güncel sürüm <code>0.1.68</code>
</p>

---

## GitIDEA nedir

GitIDEA, Rust ve Tauri 2 üzerine kurulu, IntelliJ IDEA alışkanlıklarını bilen geliştiricilere yönelik bir masaüstü IDE'dir. IDEA'nın kısayollarını, araç pencerelerini ve her yerde arama alışkanlıklarını korur; yanında yerel Git depoları için eksiksiz bir arayüz sunar.

Yukarı akış OpenIDEA'dan farklı olarak bu depo, Git iş akışına odaklanan bağımsız bir sürümdür: durum, commit'ler, geçmiş, dallar ve birleştirmeler; bunları destekleyen düzenleyici, proje ağacı, arama, görüntüleyiciler ve terminal ile birlikte.

## Özellikler

### Git iş akışı (çekirdek)

- **Yerel değişiklikler**: dosya durumu ve sahneleme, değişiklik listeleri, commit iletişim kutusu (dosya ve hunk bazında dahil etme, commit kontrolleri, amend)
- **Commit geçmişi**: dal grafiği, commit ayrıntıları, dosya geçmişi, Blame / Annotate, dal, yol ve yazara göre filtreleme
- **Dallar ve uzak depolar**: dal oluşturma, değiştirme, yeniden adlandırma, silme; dal karşılaştırma; fetch, pull, push; push ön kontrolü ve etiket gönderme
- **Birleştirme ve rebase**: üç panelli birleştirme düzenleyicisi, çakışma iletişim kutusu, etkileşimli rebase planı
- **Stash rafı ve yamalar**: stash listesi ve uygulama, yama uygulama
- **Worktree ve alt modüller**: worktree oluşturma ve açma, alt modül geri alma

### Düzenleyici ve gezinme

- CodeMirror 6 tabanlı düzenleyici; fark, birleştirme ve görsel fark görünümleri
- Tanıma git (Ctrl/Cmd + tıklama), satır içi blame, değişiklik işaretleri ve commit içi gezinme
- Satır numaraları, katlama, çoklu imleç, bul ve değiştir

### Çalışma alanı ve araç pencereleri

- Proje ağacı, genel arama ve değiştirme, yer imleri, son dosyalar, yapı görünümü
- Alt araç penceresinde yerleşik terminal (PTY oturumları, xterm)
- SSH bağlantı yönetimi ve terminal oturumları, Git kimlik bilgisi istemleri
- Dosya görüntüleyicileri: metin, görsel, ses/video, Markdown / MDX önizleme (Mermaid, matematik), reStructuredText, onaltılık

### Temalar ve arayüz

- Yerleşik temalar: Islands Dark (varsayılan), Islands Light, High Contrast, Solarized Light, Solarized Dark; sistem açık/koyu modunu izleme seçeneği
- Renk ve aralıklar için tasarım belirteçleri; IntelliJ temaları ve `.icls` renk şemaları içe aktarılabilir
- Varsayılan kısayollar IDEA ile aynıdır; VS Code, Eclipse, NetBeans ve ReSharper kısayol şemaları da yerleşiktir

## Desteklenen platformlar

| Platform      | Mimari                             |
| ------------- | ---------------------------------- |
| macOS 11+     | Apple Silicon (arm64), Intel (x64) |
| Windows 10/11 | x64, arm64                         |
| Linux         | x64, arm64                         |

Sürümler güncelleme bildirimi içerir; uygulama güncellemeleri kendisi denetleyebilir.

## Başlarken

### Kullanıcılar

Platformunuza uygun kurulum dosyasını [Sürümler](https://github.com/luode0320/idea-git/releases/latest) sayfasından indirin. İlk açılışta karşılama sayfası gelir; yerel bir klasör açabilir veya uzak bir depoyu klonlayabilirsiniz.

### Geliştiriciler

Gereksinimler: Rust 1.96+, Node.js 22+, pnpm 11+ (`mise install` araç zincirini kurabilir).

```bash
pnpm install          # ön yüz bağımlılıklarını kur
pnpm tauri dev        # masaüstü uygulamasını başlat (worktree izole, port otomatik)
pnpm build            # tür denetimi ve ön yüz paketleme
```

### Yaygın kontroller

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace

pnpm typecheck
pnpm lint
pnpm format:check
pnpm knip
pnpm test
pnpm build
pnpm e2e
```

IPC türlerini değiştirdikten sonra `pnpm gen:bindings` çalıştırın ve `src/bindings.ts` dosyasını gönderin; `pnpm check:trim` kaldırılan özelliklerden kalan izleri denetler.

## Proje yapısı

| Yol             | Açıklama                                                                      |
| --------------- | ----------------------------------------------------------------------------- |
| `crates/ide-*`  | Rust arka ucu, her alan için bir crate (`ide-vcs`, `ide-host`, `ide-core`, …) |
| `src-tauri/`    | Tauri masaüstü kabuğu ve IPC yapıştırıcı katmanı                              |
| `src/`          | Ön yüz çalışma tezgâhı (React + CSS Modules)                                  |
| `src/features/` | `activate()` dışa aktaran özellikler                                          |
| `languages/`    | Dil tanımları (algılama, yorumlar, sözdizimi desteği)                         |
| `e2e/`          | Playwright arayüz testleri                                                    |
| `fixtures/`     | Örnek ve test projeleri                                                       |

## Yukarı akışla ilişkisi

Bu depo, yukarı akış OpenIDEA projesinin bağımsız bir dalıdır: düzenleyici (fark ve birleştirme görünümleriyle), proje ağacı, arama, ayarlar, görüntüleyiciler ve IDEA kısayolları korunur; Git iş akışına odaklanır ve kendi kanalıyla yayımlanır. Yukarı akışın sponsor ve topluluk kanalları (Discord, QQ ve WeChat grupları) burada geçerli değildir; sorunlar, geri bildirim ve sürümler için [bu deponun GitHub Issues](https://github.com/luode0320/idea-git/issues) ve [sürümler sayfası](https://github.com/luode0320/idea-git/releases) kullanılır.

## Katkı

- Katkı rehberi: [CONTRIBUTING.md](CONTRIBUTING.md)
- Geliştirme kuralları ve komutları: [AGENTS.md](AGENTS.md)
- Tasarım sistemi: [DESIGN.md](DESIGN.md), [PRODUCT.md](PRODUCT.md)

## Lisans

[Apache 2.0](LICENSE). Pakete dahil üçüncü taraf varlıklar [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md) dosyasında listelenir.

<sub>JetBrains ile bağlantılı değildir. IntelliJ IDEA, JetBrains s.r.o.'nun ticari markasıdır.</sub>
