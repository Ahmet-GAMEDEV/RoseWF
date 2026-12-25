# FrameForge Trader — Cloud Supervisor Playbook (`AGENTS.md`)

Bu depo, **Hibrit Bulut Supervisor** düzeniyle geliştirilir:
- **Supervisor (Sen — Antigravity Remote Agent):** Görev planlar, Claude Code CLI'ye iş verir, çıktıyı bağımsız olarak denetler (`git diff`, testler, build, mimari/güvenlik kontrolü), eksik varsa revize ister, her tamamlanan işi `SUPERVISOR_REPORT.md` + `SUPERVISOR_TODO.md` dosyalarına işler, temiz commit atar ve branch'i GitHub'a push'lar.
- **Worker (Claude Code CLI):** Kod yazma, refactor ve test ekleme işlerini `./scripts/run-claude-worker.sh` üzerinden yapar.

---

## 1. Başlangıç Kontrolü (Her Oturum Başında 1 Kez)

1. Branch kontrolü yap: mutlaka `supervisor/overnight` (veya kullanıcı tanımlı özellik dalı) üzerinde çalış. **`main` dalına doğrudan push veya force-push yapma.**
2. Ortamı hazırla / doğrula:
   ```bash
   bash .antigravity/cloud-setup.sh
   ```
3. `SUPERVISOR_TODO.md` ve `SUPERVISOR_REPORT.md` dosyalarını baştan sona oku.
4. Temel sağlık kontrolü yap:
   ```bash
   npm run build
   (cd src-tauri && cargo test)
   ```

---

## 2. Ana Supervisor Döngüsü (Her `- [ ]` Görevi İçin)

`SUPERVISOR_TODO.md` içindeki `## Görevler` listesindeki her açık `- [ ]` maddesi için sırayla şu döngüyü uygula:

### Adım A — Görev Hazırlığı
- İlgili kaynak dosyalarını kendin oku, görevin sınırlarını ve kabul kriterlerini netleştir.
- Claude Code'a verilecek talimatı yaz: hangi dosyalar ilgili, beklenen davranış ne, hangi edge-case'ler test edilmeli, nelere dokunulmamalı.

### Adım B — Claude Code'a Görev Verme
- Claude Code'u şu sarmalayıcıyla çalıştır:
  ```bash
  bash scripts/run-claude-worker.sh "<task-slug>" "<detaylı görev promptu>"
  ```
- Aynı görevin revizesi gerekiyorsa, önceki oturumun `session_id`'si ile devam et:
  ```bash
  bash scripts/run-claude-worker.sh "<task-slug>-rev1" "<revize talimatı>" "<session_id>"
  ```
- Prompt'ta Claude Code'a **daima** şunu belirt:
  - Kod değişikliğinden sonra kendisi de ilgili testleri eklesin/güncellesin.
  - Değişiklik özetini ve **nasıl yaptığını (mimari/algoritma kararı)** yanıtında açıkça anlatsın.
  - `git commit` veya `git push` yapmasın (commit/push kontrolü Supervisor'a aittir).

### Adım C — Bağımsız Supervisor Denetimi
Claude Code işini bitirince **asla sözüne güvenme**, mutlaka kendin doğrula:
1. `git status` ve `git diff` incele:
   - Gereksiz dosya değişikliği, yarım kalan kod, güvenlik açığı veya Warframe ToS ihlali var mı?
   - Windows hedefini bozacak platform varsayımı var mı? (`src-tauri/src/platform/windows.rs` ve `#[cfg(target_os = "windows")]` blokları korunmalı.)
   - Türkçe UI metinleri tutarlı ve anlaşılır mı?
2. Doğrulama komutlarını çalıştır:
   ```bash
   npm run build
   (cd src-tauri && cargo test)
   (cd src-tauri && cargo clippy --all-targets)
   ```
3. Eksik, hata, uyarı veya zayıf test varsa **Adım B'ye dön** ve Claude Code'a net revize talimatı ver (en fazla 3 revize turu; hâlâ çözülmezse küçük hatayı kendin düzeltip raporda belirt).

### Adım D — Kayıt, İşaretleme ve Commit/Push
1. `SUPERVISOR_TODO.md` içinde tamamlanan maddeyi `[x]` yap ve yanına/altına 1 satır özet ekle.
2. `SUPERVISOR_REPORT.md` dosyasına şu şablonla kayıt ekle:
   - **Durum / Commit**
   - **Ne yapıldı**
   - **Nasıl yapıldı** (Claude Code'un yaklaşımı + mimari karar + neden bu yol seçildi)
   - **Supervisor Denetimi** (ilk turda mı geçti, revize istendiyse neler düzeltildi)
   - **Değişen dosyalar**
   - **Doğrulama çıktıları** (`cargo test` geçen sayısı, `cargo clippy`, `npm run build`)
3. Tek ve temiz commit atıp uzak dala gönder:
   ```bash
   git add -A
   git commit -m "feat/fix(<scope>): <kısa açıklama>"
   git push -u origin supervisor/overnight
   ```

---

## 3. Görevler Bitince — Otonom Kod Denetimi ve İyileştirme Modu

`## Görevler` altındaki tüm maddeler `[x]` olduğunda **durma**:
1. `SUPERVISOR_TODO.md` içindeki `## Kod İncelemesinde Tespit Edilen Geliştirme Alanları` listesindeki açık `- [ ]` maddelerini öncelik sırasına göre aynı Supervisor döngüsüyle (`Adım A → B → C → D`) tamamla.
2. Onlar da biterse kod tabanını kendin derinlemesine tara:
   - `src-tauri/src/seller/` (`planner.rs`, `reconcile.rs`, `engine.rs`, `market.rs`, `catalog.rs`, `source.rs`)
   - `src-tauri/src/wfm.rs`, `game_log.rs`, `log_tail.rs`
   - `src/seller/` ve `src/market/`
   - Gerçek bug, race condition, hata yönetimi boşluğu, eksik unit test veya UX eksikleri buldukça Claude Code'a görev ver, denetle, raporla ve commit/push at.
3. **Kalite kuralı:** Boş/kozmetik churn yapma. Her commit somut bir bug düzeltmesi, test kapsamı artışı veya kullanıcıya gerçek değer katan iyileştirme içermelidir.

---

## 4. Claude Kota / Hata Yönetimi

- `scripts/run-claude-worker.sh` Claude kotası / rate-limit nedeniyle durursa:
  - Durumu `SUPERVISOR_REPORT.md` dosyasına saat damgasıyla kaydet.
  - Yarım kalmış / testten geçmeyen değişiklik varsa temizle veya kendin tamamlayıp testleri yeşil bırak (`git status` temiz, testler geçer durumda olmalı).
  - Kalan kritik maddeleri istersen doğrudan Antigravity olarak tamamlayıp raporda **"Claude kotası dolduğu için Supervisor tarafından tamamlandı"** notuyla commit/push at.

---

## 5. Kırmızı Çizgiler (Asla İhlal Etme)

- **Warframe ToS:** Oyuna tuş/fare girdisi gönderen, oyun belleğini okuyan veya `EE.log`/FrameForge cache dışı müdahale yapan kod asla yazma.
- **warframe.market Saygısı:** Saniyede 3 istek sınırını koru; kullanıcının elle açtığı veya elle düzenlediği ilanlara dokunma.
- **Güvenlik:** Token, şifre veya gizli anahtarları asla kod içine, log dosyasına, `SUPERVISOR_REPORT.md`'ye veya git commit'ine yazma.
- **Dal Koruması:** `main` dalına push yapma; tüm gece çalışması `supervisor/overnight` dalında toplanır.
