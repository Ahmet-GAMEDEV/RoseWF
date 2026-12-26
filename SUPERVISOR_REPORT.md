# FrameForge Trader — Geliştirme ve Denetim Raporu

Her tamamlanan görev ve kod denetimi turu aşağıya kronolojik olarak eklenir.

## Rapor Şablonu (Claude Code her görev sonrası doldurur)

### [Görev #] Görev Başlığı
- **Durum:** Tamamlandı / Kısmi / Engellendi
- **Commit:** `<hash>`
- **Ne yapıldı:** (Kısa özet)
- **Nasıl yapıldı:** (Hangi yaklaşım/algoritma seçildi, neden böyle kuruldu)
- **Değişen dosyalar:** (Dosya listesi)
- **Doğrulama:** (`cargo test`, `cargo clippy`, `npm run build` sonuçları)
- **Notlar / Sonraki öneriler:** (Varsa)

---

## Başlangıç Durumu (25-26.12.2026)
- **Başlangıç HEAD:** `f0575a8` (`Keep only the trading module and add an automatic seller`)
- **Çalışma Dalı:** `supervisor/overnight`
- **Temel Test Durumu:** `cargo test` → **73 passed, 0 failed**, `npm run build` → başarılı
- **Bulut Hibrit Altyapısı:**
  - `AGENTS.md`: Antigravity Remote Agent Supervisor oyun kitabı (otomatik okunur)
  - `.antigravity/cloud-setup.sh`: Linux bulut sandbox kurulum script'i (Node, Rust/Tauri kütüphaneleri, Claude Code CLI)
  - `scripts/run-claude-worker.sh`: Claude Code CLI sarmalayıcı (`-p`, `acceptEdits`, JSON log, kota/rate-limit algılama)
  - `src-tauri/src/platform/unix.rs`: Linux bulut sandbox'ında `cargo test` ve `cargo clippy` çalışması için platform uyumluluk katmanı (Windows kodu değişmedi)
- **Supervisor İlk Kod İncelemesi:** Tamamlandı, bulgular `SUPERVISOR_TODO.md` içine eklendi.

---

### [Görev 1] Çekirdek Hata Düzeltmeleri (Önbellek, Teklif ID, Config Sınırları & CLI)
- **Durum:** Tamamlandı
- **Commit:** `task1-core-bugfixes` (aşağıdaki commit ile push'landı)
- **Ne yapıldı:**
  1. Manuel "Şimdi hesapla" (`Engine::run_now`) tetiklemesinde order book önbelleği (`LiveMarket::forget_books`) temizlenerek taze piyasa derinliği çekilmesi sağlandı.
  2. `Offer` yapısına artan benzersiz `id: u64` eklendi; `dismiss_offer(id)` ve UI (`key`, kopyalandı durumu, Kapat butonu) dizi indeksi yerine `id` kullanacak şekilde güncellendi.
  3. `Config::sanitized()` içine `daily_trades.min(100)` sınırı eklendi (`0` = sınırsız korunarak UI ile tam tutarlılık).
  4. `load_store()` / `load_saved_config()` ortaklaştırıldı ve CLI `plan_once()` fonksiyonunun kayıtlı `trader_state.json` ayarlarını okuması sağlandı.
- **Nasıl yapıldı:**
  - Claude Code, `run_cycle()` içindeki önbellek temizleme adımını `begin_cycle(&mut LiveMarket)` yardımcı metoduna ayırarak ağ/envanter bağımlılığı olmadan doğrudan birim testi yazılabilir bir mimari kurdu.
  - `Offer.id`, `Inner.next_offer_id` üzerinden aynı mutex kilidi altında atanarak yeni fısıltı gelmesi ile kullanıcı tıklaması arasındaki yarış durumu kökten giderildi.
  - Uygulama (`Engine::new`) ve CLI (`plan_once`) aynı `load_store()` yolunu paylaşarak davranış ayrışması önlendi.
- **Supervisor Denetimi:** İlk turda testler ve clippy uyarısız geçti; `git diff` denetiminde `SellerView.tsx` satır 177'de eksik boşluk (`key={o.id}className=...`) tespit edilip Supervisor tarafından düzeltildi ve `npm run build` yeniden doğrulandı. Windows `#[cfg(windows)]` bloklarına dokunulmadı.
- **Değişen dosyalar:** `src-tauri/src/seller/engine.rs`, `src-tauri/src/seller/engine_tests.rs`, `src-tauri/src/seller/market.rs`, `src-tauri/src/seller/planner.rs`, `src-tauri/src/seller/planner_tests.rs`, `src-tauri/src/lib.rs`, `src/seller/types.ts`, `src/seller/SellerView.tsx`
- **Doğrulama çıktıları:** `cargo test` → **78 passed, 0 failed** (+5 yeni test); `cargo clippy --all-targets` → **0 uyarı**; `npm run build` → başarılı.

---

### [Görev 2] Güvenli Envanter & Fiyat Koruması (Mastery Eşiği ve 4 Gün Undercut Koruması)
- **Durum:** Tamamlandı
- **Commit:** `task2-mastery-and-undercut-guard` (bu raporla birlikte push'landı)
- **Ne yapıldı:**
  1. `source.rs` içinde `parse_mastered()` eklendi: `mastery-progress-v1.json` dosyasında sadece anahtar varlığı yerine Warframe/Companion/Archwing/Necramech/K-Drive için **900.000 XP**, silahlar ve diğerleri için **450.000 XP** max-rank eşiği kontrol ediliyor; geçersiz/null/negatif değerler yok sayılıyor ve opsiyonel `mastered` dizisi birleştiriliyor.
  2. `reconcile::Managed` yapısına geriye uyumlu `#[serde(default)] pub repriced_at: Option<DateTime<Utc>>` eklendi; yalnızca başarılı fiyat düşüşü güncellemelerinde ayarlanıyor.
  3. `planner::Listed` yapısına `hours_since_reprice` ve `current_price` eklendi; 96+ saatlik bir ilan son 24 saat içinde fiyat kırdıysa tekrar `cheapest - 1` yapmıyor ve mevcut düşük fiyatını koruyarak rakiple ping-pong salınımına girmiyor (taban `%60` ve yüksek alıcı teklifi önceliği korunuyor).
- **Nasıl yapıldı:**
  - `GameData::load()` artık önce `items` haritasını oluşturup kategori bilgisini `parse_mastered()` fonksiyonuna veriyor, böylece yarı kasılmış Prime Warframe parçaları yanlışlıkla satılmıyor.
  - Undercut koruması için `engine.rs` içinde `listed_state()` yardımcı fonksiyonu çıkarıldı; `Action::Update` içinde `price < m.price` koşuluyla `m.repriced_at = Some(now)` kaydediliyor.
- **Supervisor Denetimi:** İlk turda Claude Code, 1p indirimin ardından rakip eski fiyatta kalırsa 10 dk sonraki döngüde `min(cheapest)` yüzünden fiyatın tekrar yukarı zıplayıp ping-pong yapabileceğini tespit etti. Supervisor olarak Revize 1 istendi; `Listed.current_price` eklenerek 24 saat boyunca indirilen fiyatın korunması sağlandı ve özel senaryo testiyle doğrulandı. Windows blokları korunmuş, eski state JSON dosyalarıyla geriye uyumluluk test edilmiştir.
- **Değişen dosyalar:** `src-tauri/src/seller/source.rs`, `src-tauri/src/seller/reconcile.rs`, `src-tauri/src/seller/planner.rs`, `src-tauri/src/seller/planner_tests.rs`, `src-tauri/src/seller/engine.rs`, `src-tauri/src/seller/engine_tests.rs`, `src/seller/types.ts`
- **Doğrulama çıktıları:** `cargo test` → **87 passed, 0 failed** (+9 yeni test); `cargo clippy --all-targets` → **0 uyarı**; `npm run build` → başarılı.
