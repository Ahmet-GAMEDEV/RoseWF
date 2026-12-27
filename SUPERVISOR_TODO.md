# FrameForge Trader — To-Do Listesi ve Claude Code Yönergesi

Bu dosya hem kullanıcı görev listesi hem de Claude Code + Supervisor çalışma talimatnamesidir.

---

## Çalışma Kuralları (Claude Code & Supervisor için)
1. **Sıralı ve eksiksiz ilerle:** Görevleri yukarıdan aşağıya sırayla yap. Bir görev tam doğrulanmadan diğerine geçme.
2. **Her görevde doğrulama şart:**
   - Rust değişikliklerinde: `cd src-tauri && cargo test` ve `cargo clippy --all-targets`
   - Frontend değişikliklerinde: `npm run build` (`tsc && vite build`)
   - Hepsi hatasız geçmeden görevi `[x]` yapma.
3. **Her görevde "Nasıl Yapıldı" raporu yaz:**
   - Görevi bitirince bu dosyada ilgili maddeyi `[x]` yap ve altına kısa özet ekle.
   - `SUPERVISOR_REPORT.md` dosyasına mutlaka detaylı kayıt düş (Durum/Commit, Ne yapıldı, Nasıl yapıldı, Supervisor Denetimi, Değişen dosyalar, Doğrulama çıktıları).
4. **Temiz git commit:** Her tamamlanan görev sonunda tek ve açıklayıcı bir commit at (`main` yerine `supervisor/overnight` branch'inde çalış).
5. **Görevler bitince boşta kalma — Otonom Denetim & Yeni Hedefler:**
   - Tüm görevler bittiğinde kodu derinlemesine denetle, gerçek bug'ları ve eksikleri düzelt, yeni yararlı hedefler/arayüzler ekle, test kapsamını artır ve her bulguyu `SUPERVISOR_REPORT.md`'ye kaydet.
6. **Güvenlik sınırı (Warframe ToS):** Oyuna asla tuş/fare girdisi gönderme, oyun belleğini okuma, AFK atlatma kodu yazma, `warframe.market` hız sınırını (3 istek/sn) aşma, kullanıcının elle açtığı/değiştirdiği ilanlara dokunma.

---

## Görevler

- [x] **1. Çekirdek Hata Düzeltmeleri (Önbellek, Teklif ID, Config Sınırları & CLI):**
  - *Tamamlandı:* `run_now()` ile order book önbelleği sıfırlanıyor, `Offer.id` ile index race condition çözüldü, `daily_trades <= 100` clamp eklendi ve CLI `plan_once()` kayıtlı kullanıcı ayarlarını okuyor.

- [x] **2. Güvenli Envanter & Fiyat Koruması (Mastery Eşiği ve 4 Gün Undercut Koruması):**
  - *Tamamlandı:* `parse_mastered` ile kategori bazlı max-rank affinity eşiği (900k / 450k XP) eklendi; 96+ saatlik ilanlarda `repriced_at` + `current_price` ile hem 24 saatlik dibe yarış koruması hem de ping-pong önleme sağlandı.

- [x] **3. Akıllı Ticaret & Trend/Gelecek Değerlendirme + Gelişmiş Whisper Fiyat Kontrolü:**
  - *Tamamlandı:* 7g vs 15–90g trend ivmesi (`Sales.trend_pct`), yükseliş trendindeki likit eşyalarda 48s yüksek kâr marjı (`rising_margin_pct`, tavan korumalı) ve canlı ilan fiyatına karşı yüzdelik fark/lowball uyarılı whisper kontrolü eklendi.

- [x] **4. Takas Sonrası Kalıp Teşekkür Fısıltısı (`EE.log`) & Kapsamlı Edge-Case Testleri:**
  - *Tamamlandı:* Özelleştirilebilir kalıp teşekkür fısıltısı (`thankYouMessage`, `autoCopyThankYou`, `Notice::TradeCompleted`, odak dönüşü yeniden deneme ve Satışlar kopyalama) + 17 yeni edge-case unit testi (`game_log`, `engine`, `wfm`) eklendi.

- [x] **5. Düşük RAM & Rust/Frontend Performans Optimizasyonu:**
  - *Tamamlandı:* Versiyonlu `seller_state_if_changed` + `Option<Arc<Plan>>` ile boşta sıfır klonlama/IPC/re-render; 256 sınırlı `books` önbelleği, `Catalog`/`GameData`/`mirror` `shrink_to_fit()`, `by_name` zero-alloc hızlı yolu, `Holding.key` ön-hesaplama ve `React.memo`/`useMemo`/`useCallback`.

- [x] **6. Ticaret UX Güçlendirmeleri (Anında Alıcı Fısıltısı, Ayarlanabilir Dukat & Tablo Araçları):**
  - *Tamamlandı:* `DucatThresholds` (ayarlanabilir 15–25d / 45–65d / 100d eşikleri), `DucatLine.platValue` (`p/100d` oranı + Baro listesi kopyalama), anında alıcıya WFM fısıltı kopyalama, `tableTools.tsx` (arama, kategori filtresi, 3 durumlu sütun sıralama) ve `SalesSummary` (günlük/haftalık/toplam + ilk 5 kazandıran) eklendi.

- [x] **7. Windows Sistem Tepsisi (Minimize to Tray):**
  - *Tamamlandı:* Tauri v2 `tray-icon` özelliği, `Config.minimize_to_tray` (varsayılan kapalı), sağ tık tepsi menüsü (`Pencereyi göster`, `Canlı satışı başlat / Durdur`, `Çıkış`), sol tık pencere açma, `catch_unwind` ile güvenli Linux/Windows kurulumu ve ikinci kopya koruması eklendi.

- [x] **8. Premium Orokin/Warframe Arayüz Yenilemesi & Yeni Analitik/Fırsat Ekranları:**
  - *Tamamlandı:* Orokin/Void koyu cam tema (`tailwind.css`, `tauri.conf.json` `#080b11`), geometrik SVG amblemli 4 sekmeli komuta başlığı, `OpportunitiesView.tsx` (Anında Alıcılar / Yükseliş / En Değerli / Düşüş Uyarısı), `AnalyticsView.tsx` (14 günlük SVG platin grafiği + portföy dağılımı + ilk 5 liderlik tablosu), `DailyStat` Rust serisi ve 3 gruplu cilalanmış ayar/satıcı ekranları eklendi.

---

## Kod İncelemesinde Tespit Edilen Geliştirme Alanları (Otonom Denetim Havuzu)

- [x] **A1. Eskiyen ilanın indirimli fiyatının `min_price` / dukat eşiği altına düşüp silinip yeniden açılma döngüsü (`planner.rs`):**
  - *Tamamlandı:* `floored_list_price()` ile piyasa tazeyken eşiğin üstünde olan ilanların yaş indirimi `min_price` / dukat eşiğinde duruyor (sil-aç döngüsü önlendi); gerçek piyasa çöküşünde normal eleniyor.
- [x] **A2. Oyun odaktayken yerel Windows pano kopyalama (`platform/windows.rs` / `lib.rs`):**
  - *Tamamlandı:* `platform::copy_to_clipboard` (`OpenClipboard`/`SetClipboardData`, `CF_UNICODETEXT`, 5×10ms yeniden deneme, sıfır tuş girdisi) ve `TradeEvent.copied` + WebView yedeği eklendi.
- [x] **A3. UI Donmalarını Önleme — Senkron `wfm_commands.rs` Ağ Komutlarını `spawn_blocking`'e Taşıma (`wfm_commands.rs`):**
  - *Tamamlandı:* Ağa çıkan 17 WFM komutu ortak `blocking()` yardımcısıyla `async fn` + `spawn_blocking`'e taşındı; ek olarak `auction_ids` eşzamanlı yazma kilidi, `wfm.rs` atomik `try_acquire_auction` rate-limit düzeltmesi ve `ItemMarketPopup` bayat rank yanıtı koruması eklendi.
- [x] **A4. `WfmTrading` & `ItemMarketPopup` Orokin Tema Bütünleşmesi + Satıcıdan Tek Tık Canlı Piyasa Penceresi + Frontend Unit Testleri (`src/market/`, `src/seller/`, `package.json`):**
  - *Tamamlandı:* `ItemMarketPopup` ve `WfmTrading` Orokin/Void temasıyla bütünleştirildi, Esc kapatma ve `OrderRow` timer temizliği eklendi, Satıcı/Fırsatlar satırlarından tek tık canlı piyasa penceresi açılıyor, sıfır bağımlılıklı Node 22 `npm test` (15 test) eklendi.
- [x] **A5. Relic `subtype` Emir Defteri & İlan Desteği + "Eşitle" Form Güncellemesi + `WfmTrading` Türkçe Bütünlüğü (`wfm.rs`, `wfm_commands.rs`, `ItemMarketPopup.tsx`, `WfmTrading.tsx`):**
  - *Tamamlandı:* `item_orders` + `wfm_create_order` `subtype`/`perTrade` desteği, popup alt-tür seçici, `mod_rank`→`rank` API uyuşmazlığı ve paket birim fiyat düzeltmesi, açık formda "Eşitle" güncellemesi, `popupLogic.ts` testleri (`npm test` 19/19) ve `WfmTrading` tam Türkçe yerelleştirme tamamlandı.
- [x] **A6. Toplu Emir Birim Fiyat Sıralaması (`wfm.rs`) & Dayanıklı Atomik Dosya Yazımı (`paths.rs`):**
  - *Tamamlandı:* `item_orders()` toplu (`perTrade > 1`) emirleri 15 sınırı öncesinde birim fiyata (`platinum / perTrade`) göre sıralıyor; `paths.rs::atomic_write()` benzersiz `.{name}.{pid}.{counter}.tmp` adı, Windows `PermissionDenied` yeniden denemesi ve hata temizliği ile güçlendirildi (+4 Rust testi).
- [x] **A7. Arka Plan Bildirim Güçlendirmesi — Sesli Uyarı, Görev Çubuğu Parlatma, Sağ Üst Trendli Bildirim Kartı, `/invite` Kopyala & Test Butonu (`engine.rs`, `planner.rs`, `lib.rs`, `src/seller/`):**
  - *Tamamlandı:* `Offer` üzerine 1 haftalık trend (`trendPct`, `trend`) eklendi; zengin Windows bildirimi (alıcı + eşya + fiyat + trend, satış/alım/takas oyuncu adı), görev çubuğu parlatma (`request_user_attention`), sıfır bağımlılıklı Web Audio uyarı sesleri (`sound.ts`), sağ üst bildirim kartları (`ToastStack.tsx`, odak dışı duraklama + `/invite` + cevap kopyala) ve ayarlardan 1 tık "Test bildirimi gönder" butonu eklendi.
- [x] **A8. Derin Bellek (RAM) Optimizasyonu Turu 2 (`catalog.rs`, `market.rs`, `source.rs`, `engine.rs`, `WfmTrading.tsx`):**
  - *Tamamlandı:* `ItemTags(u8)` 1 baytlık etiketler, `has_subtypes: bool`, `Catalog::from_bytes` + tipli `parse_mirror_bytes` + ham bayt önbelleği (`cached_bytes`), `source.rs` streaming `ItemMap` (çift `unique_name` kaldırıldı), `Stopped` modunda `release_idle_memory()`, `App.tsx` tembel `wfmItems` yükleme ve `WfmTrading` 100 fısıltı üst sınırı eklendi (+9 yeni test).
- [x] **A9. Optimizasyon Paketi 1 — Riven Yenileme/Budama, `[profile.release]`, Tek TLS Yığını, Zero-Clone `item_orders` & GPU-Dostu Animasyon (`Cargo.toml`, `wfm.rs`, `wfm_commands.rs`, `market.rs`, `App.tsx`, `WfmTrading.tsx`, `tailwind.css`):**
  - *Tamamlandı:* `rustls`+`webpki-roots` kaldırılıp tek `native-tls` yığınına geçildi, `[profile.release]` (`lto=true`, `codegen-units=1`, `strip=true`, `opt-level="s"`, unwind korunarak) eklendi, `item_orders()` zero-clone `take()`+`partition()` oldu, riven yenileme `listings-changed`'dan ayrılıp kapalı/404 ID budama + `coalesce` + `React.memo(WfmTrading)` eklendi, `live-dot` GPU-composited `transform`+`opacity` animasyonuna çevrilip pencere odak dışı/gizliyken durduruldu (+4 Rust, +3 frontend testi).
- [x] **A10. Optimizasyon Paketi 2 — Kilit Dışı Compact `save()` + `sync_all`, Ayrı `planVersion` & Ortak/Budanan Disk Önbelleği (`paths.rs`, `engine.rs`, `market.rs`, `wfm_commands.rs`, `lib.rs`, `App.tsx`):**
  - *Tamamlandı:* `paths.rs::atomic_write()` `sync_all()` + kapatma ekledi; `engine.rs` iki aşamalı kilit dışı compact `save()` (`prepare_save`/`flush_save`, monotonik sıra + başarısızlıkta tekrar deneme + `shutdown()` beklemesi + değişiklik yoksa `apply()` yazmama) ve ayrı `planVersion`/`planUnchanged` IPC atlamasına geçti; `market.rs` ile `wfm_commands.rs` `market_items.json` (tek indirme kilidi) ve kırpılmış `stats/{slug}.json` (5 alan + 12 saatlik 404 önbelleği + slug güvenlik kontrolü + 7 günlük budama) önbelleğini paylaşıyor (+11 Rust testi).
- [x] **A11. Optimizasyon Paketi 3 — Tepside WebView2 Düşük RAM + Gizli Poll Yavaşlatma + `log_tail`/`EE.log` Zero-Alloc & Kararlı Log Key (`lib.rs`, `log_tail.rs`, `engine.rs`, `game_log.rs`, `reconcile.rs`, `App.tsx`, `SellerView.tsx`):**
  - *Tamamlandı:* Windows tepsi gizlemede WebView2 `SetIsVisible(false)` + `ICoreWebView2_19::SetMemoryUsageTargetLevel(LOW)` (açılınca `true`/`NORMAL`, sıfır yeni crate); `App.tsx` gizliyken 15 sn poll + görünürde anında yenileme; `log_tail::read()` büyümeyen dosyada erken dönüş; `EE.log` zero-alloc ASCII arama + `shrink_to(4096)` + boşta 5 sn uyku; kararlı `LogLine.id` DOM key; `reconcile.rs` aynı-döngü vanished-cooldown hatası düzeltildi (+7 Rust testi).
- [x] **A12. Açık Kaynak Warframe Yenilikleri — Set Tamamlama Danışmanı (`NearSet`), Satış Stratejisi Modları (`Strategy`), Hızlı Fısıltı Cevabı & CSV Dışa Aktarma (`planner.rs`, `OpportunitiesView.tsx`, `AnalyticsView.tsx`, `SellerSettings.tsx`, `SellerView.tsx`):**
  - *Tamamlandı:* Sıfır ek HTTP istekli `NearSetLine` (Set Tamamlama Fırsatları + tek tık eksik parça piyasa incelemesi), `Strategy` (`Balanced`/`FastCash`/`MaxPlatPerTrade`) strateji seçici ve rozeti, tek tık `2 dk` görevdeyim fısıltısı (`busyWhisper`), `seller_all_sales` + brüt satış/alım özeti + Excel-uyumlu UTF-8 BOM/formül korumalı CSV dışa aktarma (`exportCsv.ts`) eklendi; Linux + Windows `cargo check`/`clippy` uyarısız geçti (+10 Rust, +9 frontend testi).
- [x] **A13. Rattle Değerlendirmesi + Rattle-Tarzı Sözleşme/İnvaryant Doğrulama Paketi + Poll Testleri + Son Optimizasyon & Tam Çapraz Doğrulama (`planner.rs`, `reconcile.rs`, `wfm.rs`, `contracts_tests.rs`, `pollSchedule.ts`):**
  - *Tamamlandı:* `anthropics/rattle` teknik olarak değerlendirildi (Linux x86-64 glibc-siz, unmaintained research preview, Windows hedefi yok → üretim kodu Rust'ta kaldı); Rattle-tarzı `debug_assert!` son-koşul sözleşmeleri + 6 deterministik invaryant testi (`contracts_tests.rs`, 20.000 fiyat + 1.800 plan senaryosu) 2 gerçek köşe hatasını yakalayıp düzeltti (`prime_sets` çift parça birleştirme & `match_sale` fazla kapatma koruması); `pollSchedule.ts` (5 test) + `keepSame.ts` + `React.memo` eklendi; Linux + Windows (`x86_64-pc-windows-gnu`) + `[profile.release]` (`8.1 MB` GUI, `1.1 MB` CLI) doğrulamaları 0 hata / 0 uyarıyla geçti.
- [x] **A14. Detaylı Güvenlik Denetimi & Sertleştirme (`tauri.conf.json`, `capabilities/default.json`, `wfm.rs`, `paths.rs`, `src/ItemImg.tsx`):**
  - *Tamamlandı:* CSP sıkılaştırıldı (`connect-src`, `object-src 'none'`, `base-uri 'none'`, `form-action 'none'`, `frame-ancestors 'none'`), kullanılmayan `opener:default` izni kaldırıldı, tüm WFM yol/sorgu parametrelerine `validate_path_segment` + `https_only` yönlendirme koruması + `create_order` tür doğrulaması eklendi, `WfmSession` maskeli `Debug` + `redact_sensitive` (Bearer/JWT/JSON token/password) + 32 MB yanıt sınırı uygulandı, Unix'te `0o600` dosya izni ve `safeImageUrl` görsel doğrulaması eklendi (+10 Rust, +2 frontend testi).
- [x] **A15. Piyasa Araştırması, Farm Rehberi (Relic/Mod Drop) & Canlı Riven Fiyatlandırıcı Motoru (`src-tauri/src/seller/intel.rs`, `source.rs`, `wfm.rs`, `wfm_commands.rs`, `lib.rs`):**
  - *Tamamlandı:* Sıfır yeni crate ile streaming Rust analitik motoru (`intel.rs`, `market_intel_load`), `relics.run` 7/30 günlük tarihçe agregasyonu (35 gün budama + ayna fallback), 7 kategori pazar payı, resmi DE `drops.warframestat.us` drop tablolarıyla Prime/Relic (Açık/Vaulted + en yüksek oranlı nod) & Mod farm rehberi, DE `weeklyRivensPC.json` tam riven piyasası + salt-okunur FrameForge `load_owned_rivens` fiyat tahmini ve hız sınırlı `wfm_search_riven_auctions` eklendi (+11 Rust testi, Linux + Windows uyarısız).
- [x] **A16. "Piyasa Rehberi & Şablonlar" Arayüzü + Riven Fiyatlandırıcı + Optimizasyon & Tam Çapraz Doğrulama (`src/intel/`, `src/App.tsx`):**
  - *Tamamlandı:* Tembel yüklenen 5. sekme **"Piyasa Rehberi"**, 7 Gün / 1 Ay seçici, kategori pazar payı SVG Donut + yatay bar grafiği (Ciro % / Hacim %), 5 hazır kâr şablonu (`Liderler`, `Prime & Relic Farm`, `Mod Farm`, `Canlı Riven Piyasası` + on-demand `Canlı WFM` ilanları, `Envanterimdeki Rivenler + Manuel Fiyat Hesaplayıcı`), `content-visibility:auto` + 50'şerli sayfalama optimizasyonu eklendi; 277 test (224 Rust + 53 frontend), Linux + Windows (`x86_64-pc-windows-gnu`) clippy (0 uyarı) ve `[profile.release]` (`8.4 MB` GUI / `1.1 MB` CLI) doğrulandı.

---

## Product Director Subagent Yol Haritası (Araştırma → Uygulama → Üst Denetim)

- [x] **P1. Relic EV, Arıtma ROI & "Aç mı, Sat mı?" Danışmanı (`src-tauri/src/seller/intel.rs`, `src/intel/relicAdvisor.tsx`):**
  - *Tamamlandı & Product Director Onaylı:* Kesin `E[max(X1..X4)]` CDF formülüyle Solo Intact/Radiant + 4'lü Intshare/Radshare EV, Arıtma ROI (`+p/100 trace`), kapalı Intact/Radiant piyasa fiyatı, 5 kararlı şeffaf karar motoru, FrameForge envanterinden salt-okunur relic sayımı, 6. şablon **"🔮 Relic Danışmanı"** (KPI kartları, 7 sıralama, 50'şerli ARIA grid + açılır 6 ödül kırılımı + tek tık canlı WFM) eklendi; 284 test (228 Rust + 56 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P2. Prime Set Bozdurma vs Birleştirme & Likidite Analizi (`Set vs. Parts`):**
  - *Tamamlandı:* Ortak `planner::prime_recipes` kesin tarif yürüyücüsü (2× parça çarpımı dahil) + `Catalog` önek fallback'i (`Yaklaşık` rozeti), eksik fiyatlı set elemesi, darboğaz günlük likidite sınıfı (`bottleneck_part`), Vaulted + envanter tamamlama (`owned_copies`/`missing_cost`) ve 7. şablon **"⚖️ Set vs Parça"** (4 KPI, 7 sıralama, 50'şerli ARIA grid + parça kırılımı + tek tık canlı WFM) eklendi; 290 test (231 Rust + 59 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P3. Hedef Fiyat İzleme Listesi & Canlı Alarm (`Watchlist & Price Alerts`):**
  - *Tamamlandı:* `watchlist.rs` (Condvar uyku/uyanma ile 0 alarmda 0 CPU/ağ, 90 sn tur, tekil `(slug, rank, subtype)` istek paylaşımı, `item_orders_uncapped`, paket birim fiyat yuvarlaması, kendi emrini/offline'ı eleme, 30 dk cooldown + daha iyi fiyatta erken tetikleme, yarış durumu koruması, bozuk dosya yedeği), `lib.rs` 5 komut + masaüstü/görev çubuğu bildirimi, `ToastStack` 3. kart + `playWatchlistSound()`, `ItemMarketPopup` "🔔 Alarm Kur" ve `OpportunitiesView` içinde plan olmasa bile erişilen `WatchlistPanel` eklendi; 310 test (244 Rust + 66 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P5. [Öncelik #1] Sıfır Alt-Tab Tam Ticaret Otomasyonu (`Zero-Alt-Tab Autopilot`):**
  - *Tamamlandı:* 10 sn hafif oyun/envanter gözcüsü (`Stopped` iken 0 yük, 30 sn envanter debounce), sıfır-allocation `game_log::detect_game_activity` (`InMission`/`InHub`) + `mission_status_mode` (15 sn debounce), günlük takas kotası dolunca anında `invisible`, kabul edilen teklifte `auto_copy_offer` (görevdeyken `2 dk`, düşük teklifte asla kopyalamama), takas sonrası teklif kuyruğu temizleme ve `reconcile::parse_my_buy_orders`/`match_purchase` ile alım (`purchase`) sonrası WFM WTB otomatik kapatma eklendi; 325 test (259 Rust + 66 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P6. [Öncelik #2] "Gelecek İçin Stok Yap" Yatırım Danışmanı & İnteraktif Al-Sat Fiyat/Hacim Grafikleri:**
  - *Tamamlandı:* `intel.rs` sıfır ek HTTP ile günlük kronolojik tarihçe + Z-score / SMA / P20-P80 destek-direnç / Vaulted / envanter `stockpile_signals` (dengeli 35 dip + 25 zirve tavanı, `debug_assert!` invaryantlı), paylaşımlı saf SVG `PriceVolumeChart.tsx` + `chartMath.ts` (fare/klavye crosshair, uç canlı fiyat okları, 14G/30G/90G takvim dilimleme), `ItemMarketPopup` grafik yükseltmesi ve 8. şablon **"📈 Stokla & Grafikler"** eklendi; 377 test (276 Rust + 101 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P7. [Öncelik #3] Aşırı Rust & Arka Plan Sıfıra Yakın RAM Optimizasyonu:**
  - *Tamamlandı:* `platform/windows.rs` (`SetProcessWorkingSetSizeEx` + `K32EmptyWorkingSet` + `K32GetProcessMemoryInfo` yalnız `GetCurrentProcess()` üzerinde), `platform/unix.rs` (`malloc_trim(0)` + `/proc/self/statm`), `engine.rs` derin `Stopped` boşta tahliyesi (`game`+`catalog`+`market`+`shrink_to_fit`+`trim_memory`), `lib.rs` `app_memory_info`/`app_trim_memory` + tepsiye gizlenince otomatik budama, `memoryGuard.ts` ile sekme/gizli ağır state tahliyesi (`MarketIntelView` + `items`) ve Ayarlar'da canlı Bellek Yönetimi paneli eklendi; 339 test (265 Rust + 74 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P4. Mod Yükseltme (R0→R10 Endo ROI), Arcane R0↔Max Arbitrajı & 10 Loid Vosfor Paket EV:**
  - *Tamamlandı:* `source.rs` (`GameItem.rarity` lenient okuma), `endo_vosfor_data.rs` (kesin R0→R10 Endo/Kredi/eritme maliyetleri, 10 Loid Arcane koleksiyonu, geometrik geri dönüşüm serisi `calc_pack_ev` + bütünlük testi), `intel.rs` (`ItemAgg` `top_rank` takibi, `mod_flips`, `arcane_arbitrage`, `arcane_packs` + JSON/TS sözleşme testi) ve 10. şablon **"⚡ Endo & Vosfor"** (`endoVosfor.tsx`, interaktif trash-eritme eşiği ile canlı Vosfor EV yeniden hesabı) eklendi; 438 test (319 Rust + 119 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P8. [Öncelik #1] Otomatik Alım Emri Piyasa Yapıcısı (`Auto-Buyer / Spread Flipper`):**
  - *Tamamlandı:* `buyer.rs` (`BuyConfig` varsayılan kapalı, bütçe/slot/düşen-bıçak `trend <= -15%`/tavan/rakip `+1p`/hedef sluglar + `debug_assert!` invaryantları), `reconcile_buys` (manuel WTB dokunulmazlığı, elle değişen adet/fiyat/görünürlük devri, 24s cooldown, `max_bid` üstü anında indirim), `engine.rs` (`apply_buys` çift bütçe kontrolü, Deneme modu, dolan WTB cooldown'sız temizlik, kapatılınca kendi WTB temizliği) ve `SellerSettings`/`SellerView` Alım Planı UI eklendi; 403 test (301 Rust + 102 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P9. [Öncelik #2] FIFO Al-Sat Kâr/Zarar (P&L) Defteri, Oturum `p/Saat` & Portföy Likidite Analitiği:**
  - *Tamamlandı:* `engine.rs` alım (`purchase`) takaslarında `received_items` kayıt düzeltmesi (+1 Rust testi) ve `ToastStack` `"Aldığın"` etiketi, saf `fifoLedger.ts` (FIFO kısmi lot eşleştirme, ağırlıklı ROI %, açık alım lotları, çoklu paket atlama, oturum `p/saat`, 3 kovalı portföy likiditesi + anında alıcı nakdi) ve `AnalyticsView.tsx` yeni panelleri eklendi; 353 test (266 Rust + 87 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P10. [Kullanıcı Talebi & Öncelik #2] Sendika Standing En Pahalılar + Canlı Baro Ki'Teer & Ducanator (`🏛️ Sendika & Baro`):**
  - *Tamamlandı:* `syndicate_data.rs` (6 Ana Sendika + Cephalon Simaris + Kahl Archon Modları, 100+ Warframe/silah augment'i, sendika silahı ve Archwing parçası, bütünlük testi + canlı doğrulama testi), `intel.rs` (`sales_by_slug` rank 0 koruması, `syndicate_offers` en pahalı sıralı + Kahl Stock ayrı muamele, `ducanator` Prime parça Dukat/Plat, 15 dk önbellekli canlı `api.warframestat.us/pc/voidTrader` Baro kâr karar motoru + JSON/TS şema sözleşme testi) ve 9. şablon **"🏛️ Sendika & Baro"** (`baroSyndicate.tsx`, `ff_my_syndicates` chip seçici, 3 KPI, varsayılan "En Pahalı (Fiyat)" sıralaması) eklendi; 420 test (309 Rust + 111 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P11. [Öncelik #1] Akıllı Fısıltı Kuyruğu & Karşı Teklif Komuta Merkezi (`Smart Whisper Queue`):**
  - *Tamamlandı:* `engine.rs` (`OfferStage` enum, `counter_reply` tek satır temizlenmiş düşük teklif karşı fısıltısı, `auto_copied` → başlangıç aşaması senkronu, `set_offer_stage` ve en eski kabul edilebilir alıcıya `/invite` kopyalayıp o alıcının tüm açık tekliflerini `Invited` işaretleyen `copy_next_invite`), `lib.rs` (`seller_set_offer_stage`, `seller_copy_next_invite`), `whisperQueue.ts` (12 birim testi), `ToastStack.tsx` tek tık `Karşı teklif` butonu ve `SellerView.tsx` alıcı-gruplu `WhisperQueuePanel` (sıfır-wakeup `useWindowActive` bekleme sayacı) eklendi; 452 test (321 Rust + 131 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P12. [Öncelik #3] Derin Rust Bellek & Streaming Optimizasyonu:**
  - *Tamamlandı:* `catalog.rs` `Box<str>` indeks haritaları + zero-alloc `RawTags`, `source.rs` `Component` **80B → 56B (-%30)** (`Box<str>`/`Box<[Component]>`), `BufReader` akışlı dosya okuma, DOM-sız streaming `parse_mastered_reader` + boş tarif budama, `intel.rs` zero-alloc `OrderKind`/`SubtypeKind` + zero-temp `DeserializeSeed` `parse_day_into_reader` ve `MarketItem`/`GameItem`/`Component`/`ItemAgg`/`DaySample` `size_of` bellek sözleşme testleri eklendi; 454 test (323 Rust + 131 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P13. [Öncelik #1] Lowball Kalkanı (Kara Liste), Tek-Tık Ticaret Profilleri & Sessiz Saatler:**
  - *Tamamlandı:* `planner.rs` (`QuietHours`, `is_quiet_hour` gece yarısı aşımı dahil, `blocked_buyers` 200 tavanlı/tek satır temizlenmiş, `auto_block_lowball_strikes` 0..10), `engine.rs` (`lowball_strikes` 500 tavanlı takip, engelli alıcı sessiz susturma, eşik aşımında otomatik kara liste, `block_buyer`/`unblock_buyer`, sessiz saatlerde WFM `invisible` + `Snapshot.in_quiet_hours`), `lib.rs` (`seller_block_buyer`/`seller_unblock_buyer`), `presets.ts` (4 tek-tık profil + 9 test), `App.tsx` sessiz saat ses susturma, `SellerView.tsx` üst profil şeridi + `⚠️ ×N düşük teklif` & tek tık `Engelle` ve `SellerSettings.tsx` yeni ayar grubu eklendi; 465 test (325 Rust + 140 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P14. [Öncelik #2] Canlı Prime Resurgence (Varzia · Plat/Aya ROI) & Canlı Kuva Lich / Tenet Sister Fiyatlandırıcısı:**
  - *Tamamlandı:* `intel.rs` (`api.warframestat.us/pc/vaultTrader` 30 dk önbellek, tarih tabanlı aktiflik, `VarziaRelicRow` Plat/Aya Radshare & Kapalı ROI, `ending_soon` ≤7 gün uyarısı, `featured_sets` + 30g değişim, güvenli fallback + JSON/TS sözleşme testi), `wfm.rs`/`wfm_commands.rs`/`lib.rs` (sıkı whitelist doğrulamalı sıfır-arka-plan-istekli `wfm_search_adversary_auctions`, ilk 25 canlı açık artırma + taban/medyan/P75 istatistiği) ve 11. şablon **"👑 Resurgence & Lich"** (`resurgenceLich.tsx`, `resurgenceHelpers.ts`, düzeltilmiş silah slug'ları + tek tık WFM fısıltı kopyala) eklendi; 480 test (333 Rust + 147 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P15. [Öncelik #3] `React.lazy` Chunk Splitting, `LiveMarket` Idle Mirror Tahliyesi & Zero-Wakeup Timer'lar:**
  - *Tamamlandı:* `vite.config.ts` (`es2022` + `vendor-react`/`vendor-tauri` manualChunks) ve `App.tsx` `React.lazy`+`Suspense` (`MarketIntelView`, `WfmTrading`, `ItemMarketPopup`, `AnalyticsView`, `OpportunitiesView`) ile açılış uygulama JS chunk'ı **477.33 kB → 66.78 kB (-%86)** küçültüldü; `activeInterval.ts`/`useActiveInterval.ts` (6 test) ile `baroSyndicate`/`WfmTrading`/`AnalyticsView` gizli pencerede 0 timer uyanmasına geçirildi; `market.rs` `MirrorRecord` **40B** (`Option<Box<str>>`), `mirror: HashMap<Box<str>, Box<[MirrorRecord]>>` ve `LiveMarket::release_idle_memory()` içine tam `mirror` tahliyesi eklendi; 486 test (333 Rust + 153 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P16. [Öncelik #1] Manuel İlan Sağlık Denetçisi, Tek-Tık Reprice & Hızlı Oyun-İçi Mesaj Şablonları:**
  - *Tamamlandı:* `wfm.rs`/`wfm_commands.rs`/`lib.rs` (yalnız GET istekli `wfm_audit_my_orders`, 30 varyant tavanı, `evaluate_order_health` kendi kullanıcı adı + ilan ID hariç tutma, yalnız `ingame` rakipler, `perTrade` paket birim fiyat koruması + JSON/TS sözleşme testi), `orderAudit.ts` + `quickPhrases.ts` (18 yeni frontend testi) ve `WfmTrading.tsx` ("🩺 İlanlarımı Tara", `Rakibi -1p geç`/`Rakiple eşitle`, `perTrade` çarpımlı tek-tık/toplu onaylı güncelleme, eskiyeni atlama, `ff_quick_phrases` hızlı fısıltı çubuğu) eklendi; 511 test (340 Rust + 171 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P17. [Öncelik #2] "Platin / Saat" Görev & Corrupted Vault Farm Planlayıcısı (`⏱️ Platin/Saat Farm`):**
  - *Tamamlandı:* Sıfır ek HTTP ile `intel.rs` (`MissionDropSummary`, `MissionFarmRow`, `mission_farm_planner` Capture/Disruption Rot C/Spy A+B+C/Endless AABC + 23 Deimos Corrupted Mod `1/23` EV, `is_event` dışlama, `<5p`/`<0.5/gün` çöp mod eleme, `debug_assert!` invaryantları + JSON/TS sözleşme testi) ve 12. şablon **"⏱️ Platin/Saat Farm"** (`farmPlanner.tsx`, `farmPlannerHelpers.ts`, Kapalı vs Radshare + `0.7× | 1.0× | 1.3×` kişisel hız çarpanı, 3 KPI, açılır ödül kırılımı) eklendi; 523 test (344 Rust + 179 frontend), Linux & Windows clippy 0 uyarı.
- [x] **P18. [Öncelik #3] Parmak-İzli Hazır `MarketIntelReport` Disk Önbelleği (`<15 ms` Açılış) & Artık `.tmp` Temizliği:**
  - *Tamamlandı:* `intel.rs` (`Cow<'static, str>` + `Deserialize` + sıfır yeni crate `serde_json` `float_roundtrip`, deterministik 64-bit FNV-1a metadata parmak izi, sıfır-klon `CachedIntelReport<&MarketIntelReport>`, Baro/Varzia sınır geçersiz kılması, FrameForge TOCTOU yarışı koruması ve eksik gün 1 saatlik TTL), `paths.rs::prune_stale_temp_files` (yalnız uygulama dizinlerindeki >1 saatlik `.*.tmp` dosyalarını güvenli temizleme, symlink/dizin korumalı) ve `lib.rs` açılış çağrısı eklendi; 532 test (353 Rust + 179 frontend), Linux & Windows clippy 0 uyarı.
- [ ] **P21. [Öncelik #3 · RAM/CPU Optimizasyonu] Sıfır-DOM Streaming `wfm.rs` Emir Defteri Ayrıştırıcısı (`~20 MB → <200 KB` Pik RAM) & Bounded Streaming I/O:**
  - `wfm.rs::item_orders_capped` `DeserializeSeed` streaming visitor (`CompactOrder`/`CompactUser`), 32 MB sınırlı `read_json_streaming`, `watchlist.rs`/`wfm_commands.rs` bellek sıkılaştırma.
- [ ] **P19. [Öncelik #1 · Tamamlama] Son Takas Hakkı Koruması (`Trade Reserve`), Günlük Platin Hedefi & Güvenli JSON Ayar Yedekle/Geri Yükle:**
  - `planner.rs`/`engine.rs` + hazır `configBackup.ts` entegrasyonu ve ayar/komuta çubuğu bağlantısı.
- [ ] **P20. [Öncelik #2 · Tamamlama] Canlı Void Fissure × Envanter Relic Eşleştirici & Dünya Döngüleri Panosu:**
  - `world.rs` + `live_world_load` + hazır `fissuresWorld.tsx` / `fissureMatch.ts` entegrasyonu.

---

## Final Sertleştirme, Tam Uyum & Ultra-Düşük RAM Optimizasyon Fazı (Yeni Özellik Yok)

- [ ] **H1. Uçtan Uca Rust ↔ Frontend Sözleşme & Özellik Bütünlüğü Denetimi:**
  - Tüm Tauri komutları, `invoke`/event adları, JSON alan sözleşmeleri, geriye uyumluluk, hata yönetimi ve tüm sekmelerin/şablonların birlikte kusursuz çalıştığının doğrulanması.
- [ ] **H2. GUI Görsel Cilalama, Ultra-Düşük RAM & Sıfır Sızıntı Optimizasyonu:**
  - Tüm React görünümlerinde render ağaçları, memoization, DOM/WebView2 bellek ayak izi, timer/listener/WebAudio temizliği ve responsive/Orokin görsel bütünlük optimizasyonu.
- [ ] **H3. Satır Satır Rust Optimizasyonu, Güvenlik & Final Release Doğrulaması:**
  - Kalan tahsis/klon temizliği, struct boyutları, Linux + Windows (`x86_64-pc-windows-gnu`) sıfır uyarı, tüm testler yeşil ve `[profile.release]` final ikili doğrulaması.
