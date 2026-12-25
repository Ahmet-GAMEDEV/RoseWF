# FrameForge Trader

[FrameForge](https://github.com/WyrmStudios/FrameForge)'un yalnızca warframe.market bölümü,
üstüne kararları kendisi veren bir satıcı eklenmiş hâli. Özel depo.

## Ne yapar

- FrameForge'un taradığı envanteri okur, neyin fazlalık olduğuna karar verir.
- Fiyatı warframe.market'teki gerçek satışlara ve o anki ilanlara göre belirler.
- İlanları açar, fiyatlarını günceller, satılınca kapatır, para etmeyen prime parçaları dukata ayırır.
- Gelen teklifleri değerlendirir ve kopyalanmaya hazır cevap yazar.
- Warframe açıkken durumunu "oyunda" yapar, kapanınca ya da günlük takas hakkın bitince görünmez olur.

## Ne yapmaz

- **Oyundaki takası yapmaz.** Davet, takas penceresi ve onay sende. Oyuna tuş ya da fare girdisi
  göndermek Warframe kurallarına aykırıdır.
- Senin elle açtığın ya da elle değiştirdiğin ilanlara dokunmaz.
- Oyunun belleğini okumaz. Envanter FrameForge'un dosyalarından, takaslar oyunun `EE.log` dosyasından gelir.

warframe.market otomasyonu "gri alan" sayıyor ve ileride kısıtlayabilir. Program kendini açıkça tanıtır,
saniyede en çok 3 istek atar.

## Kullanım

1. FrameForge'u aç, envanteri taratsın. Envanter 24 saatten eskiyse bot yeni ilan açmaz.
2. `src-tauri/target/release/frameforge-trader.exe` dosyasını çalıştır.
3. **Deneme** modunda planı incele. Satılmasını istemediğin eşyayı **Kilitle**.
4. **İlanlar ve mesajlar** sekmesinden warframe.market'e giriş yap.
5. **Canlı** moda geç.

| Mod | Karar verir | İlan açar |
| --- | --- | --- |
| Durdur | hayır | hayır |
| Deneme | evet | hayır |
| Canlı | evet | evet |

Durum, satış geçmişi ve kayıtlar `%LOCALAPPDATA%\FrameForgeTrader` klasöründe durur. Oturum anahtarı
Windows Kimlik Bilgileri Yöneticisi'nde saklanır, şifre saklanmaz.

## Karar kuralları

| Konu | Kural |
| --- | --- |
| Mod, arcane | 1 kopya sende kalır. Yükseltilmiş kopyan varsa seviye 0 olanların hepsi satılır. |
| Prime parça | Yapmadığın ve en az yarısı toplanmış setin parçaları saklanır. |
| Set mi parça mı | Tam set, parçalarının toplamının en az %85'ini ediyorsa set olarak satılır. |
| Dukat | Parça 6p (25 dukata kadar), 8p (65'e kadar) ya da 10p (100) etmiyorsa dukata ayrılır. |
| Fiyat | En ucuz 3 ilanın ortasındaki; gerçek satışın %60'ı ile %120'si arasında. |
| Satılmayan ilan | 2 gün sonra en ucuz ilana iner, 4 gün sonra 1p altına. |
| Az satılan eşya | Haftada 20'den az satılıyorsa ilana girmez. |

Eşikler **Ayarlar** sekmesinde. Kurallar `src-tauri/src/seller/planner.rs` dosyasında, testleri yanında.

## Geliştirme

```powershell
npm install
npm run app                      # geliştirme sürümü
npx tauri build --no-bundle      # release exe
cd src-tauri; cargo test         # testler
cd src-tauri; cargo run --bin plan   # planı JSON olarak yazdırır, ilan açmaz
```

`src-tauri/src/seller/`:

| Dosya | İş |
| --- | --- |
| `source.rs` | FrameForge'un envanter dosyalarını okur |
| `catalog.rs` | Oyundaki eşyayı warframe.market eşyasıyla eşler |
| `market.rs` | Fiyat, satış ve ilan verisi, önbellek |
| `planner.rs` | Ne satılır, kaça, ne saklanır, ne dukat olur |
| `reconcile.rs` | Plan ile açık ilanlar arasındaki fark |
| `engine.rs` | Döngü, modlar, takas ve fısıltı takibi, kayıt |

## FrameForge'un diğer bölümlerini eklemek

Depo FrameForge'un geçmişini taşır, silinen her dosya geri alınabilir:

```powershell
git fetch upstream
git checkout upstream/main -- src/riven src-tauri/src/rivens.rs
```

`upstream`'e gönderme kapalıdır. Geri alınan bölümün Tauri komutlarını `src-tauri/src/lib.rs` içine,
bağımlılıklarını `Cargo.toml`'a eklemek gerekir.

## Lisans

GPL-3.0, FrameForge ile aynı. Özgün çalışma: WyrmStudios. Programı başkasına verirsen kaynak kodunu da
aynı lisansla vermen gerekir. Kişisel kullanımda böyle bir yükümlülük yok.
