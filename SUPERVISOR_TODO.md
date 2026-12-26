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

- [ ] **1. Çekirdek Hata Düzeltmeleri (Önbellek, Teklif ID, Config Sınırları & CLI):**
  - `LiveMarket::forget_books()` çağrısı: manuel "Şimdi hesapla" tetiklendiğinde eski order book önbelleği temizlenip taze fiyat çekilsin (`market.rs` / `engine.rs`).
  - Teklif kapatmada index race condition çözümü: `Offer` yapısına benzersiz `id: u64` ekle ve `dismiss_offer(id: u64)` ile kapat (`engine.rs`, `lib.rs`, `types.ts`, `SellerView.tsx`).
  - `Config::sanitized()` üst sınırları: `daily_trades` için `clamp(1, 100)` ve ilgili sınırların UI ile tutarlılığı (`planner.rs`).
  - CLI `plan` komutu (`plan_once()` in `lib.rs`) `%LOCALAPPDATA%\FrameForgeTrader\trader_state.json` (veya platform veri dizini) içindeki kayıtlı kullanıcı ayarlarını okuyabilsin, yoksa `Config::default()` kullansın.

- [ ] **2. Güvenli Envanter & Fiyat Koruması (Mastery Eşiği ve 4 Gün Undercut Koruması):**
  - `source.rs`: `mastery-progress-v1.json` ayrıştırmasında sadece anahtar varlığı yerine gerçek ustalaşma (max rank / affinity eşiği) kontrolü; max rank olmamış eşyaların parçalarının yanlışlıkla satılmasını engelle + unit testler.
  - `planner.rs` / `reconcile.rs`: 4 gün (96 saat) sonrası `listed_at` güncellenmediği için her döngüde `cheapest - 1` ile "dibe yarış" riskini engelle; kademeli fiyat indirimini kontrollü ve taban fiyat korumalı hale getir + unit testler.

- [ ] **3. Akıllı Ticaret & Trend/Gelecek Değerlendirme + Gelişmiş Whisper Fiyat Kontrolü:**
  - `market.rs` / `planner.rs`: 90 günlük ve 48 saatlik istatistiklerden fiyat trendi (yükseliş ivmesi, hacim, spread) hesapla; yükseliş trendindeki / geleceği parlak eşyalarda yüksek kâr marjı stratejisi uygula (yapılandırılabilir ayar + satırda trend/strateji rozeti ve açıklaması).
  - `engine.rs` / `SellerView.tsx`: Gelen whisper fiyatını aktif ilanımız, plan fiyatımız ve piyasa tabanıyla karşılaştır; fark yüzdesi, kâr durumu, stok/rank/subtype eşleşmesi ve net karar/yanıt üret + unit testler.

- [ ] **4. Takas Sonrası Kalıp Teşekkür Fısıltısı (`EE.log`) & Kapsamlı Edge-Case Testleri:**
  - `engine.rs` / `planner.rs` / `SellerSettings.tsx` / `SellerView.tsx`: `EE.log` üzerinden takas tamamlandığında özelleştirilebilir kalıp teşekkür mesajı üret (`/w {player} Ty for the trade! Have a great day!` vb.); son takas kartında tek tık kopyalama ve opsiyonel otomatik panoya kopyalama (ToS-uyumlu, oyuna girdi göndermez).
  - `game_log.rs`, `engine_tests.rs`, `wfm.rs`: `traded_key` (Relic subtype'ları, farklı rank'ler), çoklu eşya ve item-for-item takaslar, 401 token yenileme ve rate-limit edge-case'leri için kapsamlı unit testler.

- [ ] **5. Düşük RAM & Rust/Frontend Performans Optimizasyonu:**
  - `catalog.rs`, `market.rs`, `engine.rs`, `planner.rs`: Gereksiz clone/allocation temizliği, önbellek boyut/yaşam döngüsü sınırları (memory leak / sınırsız büyüme engeli), hızlı lookup yapıları.
  - `src/seller/` & `src/market/`: Gereksiz React re-render'ları önleme (`useMemo`, `useCallback`, `React.memo`), verimli tablo işleme.

- [ ] **6. Ticaret UX Güçlendirmeleri (Anında Alıcı Fısıltısı, Ayarlanabilir Dukat & Tablo Araçları):**
  - `Satılacak` tablosunda alıcı teklifine tek tık `/w <user> Hi! WTS [Item] for <price>p` kopyalama.
  - Ayarlanabilir Dukat eşikleri (`beats_ducats` 15/25/45/65/100 dukat eşikleri) + `Dukat` sekmesinde `p/dukat` oranı ve Baro kiosk için "Listeyi kopyala" butonu.
  - `Satılacak`, `Sırada`, `Dukat`, `Tutulan` ve `Satışlar` sekmelerinde arama kutusu, kategori filtresi ve sütun sıralama.
  - `Satışlar` sekmesinde günlük / haftalık / toplam platin kazancı ve en çok kazandıran eşyalar özeti.

- [ ] **7. Windows Sistem Tepsisi (Minimize to Tray):**
  - `src-tauri/Cargo.toml`, `lib.rs`, `tauri.conf.json`, `SellerSettings.tsx`: Windows'ta pencere kapatılınca sistem tepsisine küçültme seçeneği (aç/kapat ayarı), tepsi menüsü ("Göster", "Canlı/Durdur", "Çıkış"); Linux derlemesi ve testleri bozulmadan platform-güvenli uygulanmalı.

- [ ] **8. Premium Orokin/Warframe Arayüz Yenilemesi & Yeni Analitik/Fırsat Ekranları:**
  - `src/styles/tailwind.css`, `src/App.tsx`, `src/seller/`, `src/market/`: Modern Orokin/Void koyu estetik (altın & teal vurgular, zarif kart hiyerarşisi, canlı üst durum barı, net trend/marj rozetleri, duyarlı düzen).
  - Yeni görünümler: **Fırsatlar & Trend Panosu** (yükselişteki eşyalar, anında yüksek alıcı teklifleri, marj özetleri) ve **Kazanç & Performans Analitiği** (günlük/haftalık platin SVG grafiği, kategori dağılımı, en kârlı kalemler).

---

## Kod İncelemesinde Tespit Edilen Geliştirme Alanları (Otonom Denetim Havuzu)

Yukarıdaki 8 görev tamamlandıktan sonra otonom kod denetimi turunda ortaya çıkan ek bulgular ve yeni hedefler buraya eklenip sırayla tamamlanacaktır.
