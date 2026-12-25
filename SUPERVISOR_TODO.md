# FrameForge Trader — To-Do Listesi ve Claude Code Yönergesi

Bu dosya hem senin görev listen hem de Claude Code'un çalışma talimatnamesidir.
Aşağıdaki **Görevler** bölümüne kendi maddelerini ekle/düzenle.

---

## Çalışma Kuralları (Claude Code & Supervisor için)
1. **Sıralı ve eksiksiz ilerle:** Görevleri yukarıdan aşağıya sırayla yap. Bir görev tam doğrulanmadan diğerine geçme.
2. **Her görevde doğrulama şart:**
   - Rust değişikliklerinde: `cd src-tauri && cargo test` ve `cargo clippy --all-targets`
   - Frontend değişikliklerinde: `npm run build` (`tsc && vite build`)
   - Hepsi hatasız geçmeden görevi `[x]` yapma.
3. **Her görevde "Nasıl Yapıldı" raporu yaz:**
   - Görevi bitirince bu dosyada ilgili maddeyi `[x]` yap ve altına kısa özet ekle.
   - `SUPERVISOR_REPORT.md` dosyasına mutlaka şu başlıklarla detaylı kayıt düş:
     - **Ne yapıldı**
     - **Nasıl yapıldı** (mimari karar, algoritma/mantık, neden bu yol seçildi)
     - **Değişen dosyalar**
     - **Eklenen/güncellenen testler ve komut çıktıları**
     - **Varsa riskler / sonraki öneriler**
4. **Temiz git commit:** Her tamamlanan görev sonunda tek ve açıklayıcı bir commit at (`main` yerine `supervisor/overnight` branch'inde çalış).
5. **Görevler bitince boşta kalma — Otonom Denetim:**
   - Tüm görevler bittiğinde aşağıdaki **Tespit Edilen Geliştirme Alanları** listesinden başlayarak kodu denetle, gerçek bug'ları ve eksikleri düzelt, eksik unit testleri ekle ve her bulguyu `SUPERVISOR_REPORT.md`'ye kaydet.
   - Sırf değişiklik olsun diye gereksiz refactor yapma; her commit somut bir bug düzeltmesi, test kapsamı artışı veya kullanıcıya değer katan bir iyileştirme olmalı.
6. **Güvenlik sınırı (Warframe ToS):** Oyuna asla tuş/fare girdisi gönderme, oyun belleğini okuma, `warframe.market` hız sınırını (3 istek/sn) aşma, kullanıcının elle açtığı/değiştirdiği ilanlara dokunma.

---

## Görevler (Buraya Kendi Listeni Yaz)

- [ ] 1. (İlk görevini buraya yaz)
- [ ] 2. (İkinci görevini buraya yaz)
- [ ] 3. (Üçüncü görevini buraya yaz)

---

## Kod İncelemesinde Tespit Edilen Geliştirme Alanları (İstersen Görevlere Taşı)

Supervisor tarafından mevcut kod (`f0575a8`) incelenerek çıkarılmıştır. Beğendiklerini yukarıdaki **Görevler** listesine taşıyabilir veya Claude'un ana görevler bittikten sonra bunlara geçmesine izin verebilirsin:

### Hata / Mantık İyileştirmeleri
- [ ] **Eski order book önbelleği (`market.rs` / `engine.rs`):** `LiveMarket::forget_books()` tanımlı ama hiç çağrılmıyor; "Şimdi hesapla" basıldığında veya döngü yenilendiğinde `BOOK_TTL` (30 dk) dolmadan taze fiyat çekilmiyor. Manuel tetiklemede (veya döngü başında) önbellek temizlenmeli.
- [ ] **Teklif kapatmada index race condition (`engine.rs` / `SellerView.tsx`):** `dismiss_offer(index)` sıra numarasıyla siliyor; o sırada yeni fısıltı gelip `push_front` yaparsa yanlış teklif silinir. Her `Offer` için benzersiz `id: u64` eklenmeli.
- [ ] **Mastery / Built kontrolünü doğrula (`source.rs`):** `mastery-progress-v1.json` içinde `affinity` anahtarının varlığı (XP > 0 olsa bile) "ustalaşıldı" sayılıyor. Gerçekten max rank (30/40) olmayan eşyaların parçalarının yanlışlıkla satılmaması için `affinity` eşiği kontrol edilmeli.
- [ ] **4 gün sonrası undercut "dibe yarış" riski (`planner.rs` / `reconcile.rs`):** 96 saat dolduktan sonra `listed_at` güncellenmediği için her fiyat güncellemesinde tekrar `cheapest - 1` uygulanabilir. Fiyat düşüşü sonrası zaman/taban davranışı netleştirilip testlenmeli.
- [ ] **CLI `plan` komutu kullanıcı ayarlarını okusun (`lib.rs`):** `plan_once()` şu an `Config::default()` kullanıyor; `%LOCALAPPDATA%\FrameForgeTrader\trader_state.json` içindeki kayıtlı kullanıcı ayarlarını (kilitli eşyalar, min fiyat vb.) okuyabilmeli.
- [ ] **`Config::sanitized()` eksik clamp (`planner.rs`):** `daily_trades` için üst sınır (`min(100)`) eklenmeli; UI ile backend tutarlı olmalı.

### Kullanım ve Özellik Geliştirmeleri
- [ ] **Anında alıcıya fısıltı kopyala (`SellerView.tsx`):** `Satılacak` tablosunda "X şu an Yp veriyor" satırına tek tıkla `/w <user> Hi! WTS [Item] for <price>p` kopyalama butonu ekle.
- [ ] **Ayarlanabilir Dukat eşikleri + p/dukat oranı (`planner.rs` / `SellerSettings.tsx` / `SellerView.tsx`):** `beats_ducats` (6p / 8p / 10p) ayarlanabilir olsun; `Dukat` sekmesinde parça başına platin/dukat oranı ve oyunda Baro kiosk'ta kolay aramak için "Listeyi kopyala" butonu eklensin.
- [ ] **Tablolarda arama, tür filtresi ve sütun sıralama (`SellerView.tsx`):** `Satılacak`, `Sırada`, `Dukat`, `Tutulan` ve `Satışlar` sekmelerinde arama kutusu, kategori filtresi ve sıralama.
- [ ] **Satış istatistikleri özeti (`SellerView.tsx`):** `Satışlar` sekmesinin üstünde günlük / haftalık / toplam platin kazancı ve en çok kazandıran eşyalar özeti.
- [ ] **Windows Sistem Tepsisi (Minimize to Tray):** Uygulama arka planda sessizce çalışabilsin, kapatınca tepsiye küçültme seçeneği olsun.
- [ ] **`cargo clippy` ve eksik edge-case testleri:** `traded_key` (Relic subtype'ları, farklı rank'ler), item-for-item takaslar, 401 token yenileme ve rate-limit durumları için ekstra unit testler.
