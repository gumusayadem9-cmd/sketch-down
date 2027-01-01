# sketch-down

[![Windows için indir — x64](https://img.shields.io/badge/Windows_i%C3%A7in_indir-x64-0969da?style=for-the-badge)](https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/SketchDown-Setup-x64.exe)  ·  [Taşınabilir sürüm](https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/SketchDown-Portable.exe)  ·  [Tüm sürümler](https://github.com/gumusayadem9-cmd/sketch-down/releases)

[![Mac Intel](https://img.shields.io/badge/macOS-Intel-30363d?style=for-the-badge)](https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/SketchDown-Intel.dmg) [![Mac Apple Silicon](https://img.shields.io/badge/macOS-Apple_Silicon-30363d?style=for-the-badge)](https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/SketchDown-AppleSilicon.dmg)

**Windows 10/11 x64** · Kurulum sihirbazı Türkçedir. Taşınabilir EXE de tek başına çalışır. v0.1.1 paketleri Visual C++ çalışma zamanını ve Mesa yazılımsal çizim desteğini içerir. OpenGL başlatılamazsa uygulama Mesa ile tekrar açılır. Bu sırada kullanıcı dizininde geçici dosyalar oluşturulur. Yazılımsal çizim büyük sahnelerde daha yavaş olabilir. Yalnızca bu modu denemek için `SKETCHDOWN_GRAPHICS=software` ortam değişkenini ayarlayın.

**macOS 12 ve üzeri** · Bu Mac Hakkında ekranında Intel işlemci görüyorsanız Intel, Apple M serisi çip görüyorsanız Apple Silicon paketini indirin. DMG’yi açın ve SketchDown’u Applications klasörüne sürükleyin.

Windows dosyaları yayıncı imzası taşımaz. Mac uygulamaları yerel imzalıdır ve Apple noter onayı yoktur. İşletim sistemi uyarı gösterebilir. Dosya özetleri sürüm sayfasındadır.

SketchUp tarzı, Rust ile yazılmış hızlı ve hafif bir 3B modelleme programı.
Çiz, yüzey kendiliğinden oluşsun; it/çek, hacme dönüşsün.

*A fast, lightweight SketchUp-style push/pull modeler in Rust. The UI is available in English (Ayarlar → English).*

![Ekran görüntüsü](docs/ekran.png)

## Kaynak koddan çalıştırma

```sh
cargo run --release              # boş model
cargo run --release -- ev.skd    # dosya aç
```

[Rust](https://rustup.rs) 1.95+ ve OpenGL 3.3 gerekir. Standart Cargo derlemesi Mesa içermez. Windows paketini üretmek için GitHub Actions içindeki Windows Build, Mac için macOS DMG iş akışını kullanın.

## Araçlar

| Tuş | Araç | |
|---|---|---|
| Boşluk | Seç | Çift tık: kenarlarıyla, üç tık: bağlı her şey, sürükle: kutu; Ctrl: ekle, Shift: ekle/çıkar, ikisi: çıkar |
| Shift+Boşluk | Kement | Serbest çizgiyle ya da köşeleri tıklayarak seç |
| L | Çizgi | Kapanan düzlemsel döngüler yüzey olur, yüzey üstündeki çizgi onu böler |
| R / C | Dikdörtgen / Daire | Yüzeylerin üzerine de çizilir; dikdörtgen kare ve altın orana yakalanır, Ctrl: merkezden |
| A | 2 noktalı yay | Kenar ucunda teğet, iki kenar arasında çift tık: köşeyi yuvarla, Alt: teğet zincir |
| P | İt/Çek | Hacim, cep, delik; çift tık son mesafeyi tekrarlar. Ctrl: asıl yüzeyi bırak, Alt: komşuları esnet |
| | Yol İzle | Yolu seçip profili tıkla, ya da profili kenarlar boyunca götür, ya da Alt ile bir yüzeyin çevresini kullan |
| M | Taşı | Seçim, köşe, kenar ya da yüzey; taşırken Ctrl: kopyala |
| E | Silgi | Shift: gizle, Ctrl: yumuşat, Alt: geri göster ve sertleştir |
| B | Boya | Kapalı gruplar da boyanır; Alt: renk al, Ctrl: bağlı aynı renkler, Shift: aynı renklerin hepsi |
| T | Şerit metre | Ölçer; kenardan paralel, noktadan kılavuz bırakır. Ölçtükten sonra uzunluk yazarsan model ona göre ölçeklenir |
| G / Ctrl+G | Bileşen / Grup yap | Çift tık: içini düzenle, Esc: çık, Ctrl+Shift+G: dağıt |
| Q / S / F | Döndür / Ölçekle / Ofset | Aynala araç çubuğunda |
| O / H / Z | Yörünge / Kaydır / Yakınlaştır | Z'de yaz: `35` derece ya da `50mm`; Shift+Z: tümünü göster |

Araç çubuğunda ayrıca merkezden ve üç noktadan yay, dilim, çokgen, serbest çizim, döndürülmüş dikdörtgen, açıölçer,
ölçülendirme, metin, eksenler ve 3B metin var.

- **Kamera:** orta ya da sağ tuşla sürükle: çevresinde dön, Shift ile: kaydır, tekerlek: yakınlaş.
  Kamera menüsünde standart görünümler, paralel ve iki noktalı perspektif, önceki görünüm, yürüme ve etrafa bakma.
- **Görünüş:** sağdaki Stiller panelinde hazır stiller, röntgen, tel kafes, kenar ayarları (K: arka kenarlar), karalama çizgisi;
  stiller adlandırılıp belgede saklanır. Gölgeler panelinde tarih, saat ve konuma göre güneş; Sis.
- **Sahneler:** kamera ve görünüşü sekme olarak saklar; Page Up / Page Down ile gez, oynat.
- **Tam ölçü:** işlem sırasında yazıp Enter'a bas: `2,5` · `250cm` · dikdörtgende `3;4` · dairede `36s` (kenar sayısı) · yayda `2r` (yarıçap).
  Daire, yay, çokgen ve serbest çizgide Ctrl + / Ctrl − kenar sayısını değiştirir.
  İşlem bittikten sonra da yeni bir ölçü yazıp düzeltebilirsin; başka bir işleme ya da araca geçene kadar geçerlidir.
  `3' 6"` gibi ayak ve inç, çizerken ve taşırken `[x;y;z]` (nokta) ya da `<x;y;z>` (fark) da yazılabilir.
- **Çıkarım:** bir noktanın, kenarın ya da yüzeyin üzerinde kısa bir süre durunca ona göre hizalama, paralel, dik,
  uzantı ve daire merkezi önerilir. Shift o anki yönü ya da düzlemi basılı tutuldukça korur.
- **Kısayollar:** Pencere → Tercihler'de her komuta istediğin tuş verilebilir.
- **Kilit:** → X, ← Y, ↑ Z, ↓ son gösterilen kenara paralel, sonra dik. İlk tıktan önce de basılabilir.
- **Gizleme:** sağ tık → Gizle / Göster; Görünüm → Gizli geometri hepsini kesik çizgilerle gösterir.
- **Malzemeler:** sağdaki panelde hazır desenler, renkler ve modeldekiler; "Düzenle" ile ad, opaklık, resim (PNG, JPEG) ve
  resmin gerçek boyutu. Boya yüzeyin görünen tarafına uygulanır, iki taraf ayrı boyanabilir. Sağ tık → Doku → Konumlandır: iğnelerle taşı, döndür, boyutlandır.
- **Dosyalar:** `.skd` (JSON) kaydeder. COLLADA, OBJ, glTF (`.glb`), STL ve DXF açar ve yazar; görünümü istenen boyda PNG
  olarak, istenirse saydam arka planla kaydeder. Dosyalar pencereye sürüklenebilir.
  Kaydedilmemiş çalışmanın iki dakikada bir kopyası alınır, program çökerse sonraki açılışta önerilir.
- **Kâğıda:** Dosya → Yazdır, ya da PDF ve SVG çizim: A4–A0 kâğıt, paralel izdüşümde 1:50 gibi gerçek ölçekle.
- **SketchUp dosyaları:** `.skp` (sürüm 3 ve sonrası) Dosya → Aç ile yeni belge, İçe aktar ile bir grup olarak gelir: gruplar,
  bileşenler, malzemeler ve dokular, etiketler, sahneler, kesit düzlemleri, kılavuzlar, ölçüler, metinler. Açınca nelerin
  alınamadığı listelenir; 2020 ve öncesinin dosyalarında bazı parçalar belirtisiz eksik kalabilir. `.skp` yazılmaz.
- **Yüzeyleri kesiştir:** sağ tık → modelle, yalnızca seçimle ya da içinde bulunulan grupla; yüzeylerin buluştuğu
  yerlere kenar çizer, hiçbir şey silmez.
- **Katı araçları:** dış kabuk, birleştir, çıkar, kırp, kesiştir, böl. Kapalı grupları sırayla tıkla; katı olmayan
  grup nedeni söylenerek geri çevrilir. Sağ tık → Katı denetimi delikleri ve fazla yüzeyli kenarları listeler ve gösterir.
- **Kesit düzlemi:** bir yüzeye tıkla (oklar: eksene dik, Shift: yönü tut), Taşı ile ilerlet. Her grupta en çok bir düzlem
  keser; çift tık açar kapatır. Sağ tık: ters çevir, görünümü hizala, kesitten grup oluştur. Sahneler hangi düzlemin
  kestiğini de saklar; dolgu ve çizgi kalınlığı Stiller panelindedir.
- **Kılavuzlar:** şerit metre ve açıölçer noktalı sonsuz doğrular bırakır; yakalanır, silinir, gizlenir. Düzen → Kılavuzları sil.
- **Ölçü ve metin:** kenarı, daireyi ya da iki noktayı tıkla, sonra yerini göster. Ölçüler geometriyle birlikte değişir; tuttuğu
  köşe yok olan kırmızı görünür. Metin aracı bir şeye oklu, boşluğa tıklayınca ekrana sabit yazı koyar; çift tık düzenler.
- **3B metin:** programla gelen ya da sistemdeki yazı tiplerinden, delikleriyle kapalı bir bileşen yapar; tıkladığın yüzeye yaslanır.
- **Eksenler:** başlangıcı, kırmızıyı ve yeşilin tarafını tıkla; çizim, yakalama ve yazılan noktalar yeni eksenlere uyar.
  Yüzeye sağ tık → Eksenleri buna hizala; Görünüm → Eksenleri sıfırla.
- **Etiketler:** sağdaki panelde görünürlük, renk ve klasör; Öğe Bilgisi'nden atanır. Kapalı etiket çizilmez, seçilmez, yakalanmaz.
- **Ağaç:** grupların listesi: seç, adlandır, gizle, kilitle, sürükleyip başka grubun içine taşı.
- **Birimler:** Ayarlar → Birimler ve adımlar: biçim (ondalık, fit ve inç), duyarlık, uzunluk ve açı adımı.

## Grup ve bileşen

![Bileşen düzenleme](docs/bilesen.png)

Gruplanan geometri çevresindekilere yapışmaz. Bir **grubun** kopyaları birbirinden bağımsızdır;
bir **bileşenin** kopyalarından birini değiştirince hepsi değişir. İkisi de iç içe konabilir.
Sağdaki listeden bir bileşene tıklayınca yeni kopyası yerleştirilir. "Bağımsız yap" bir kopyayı diğerlerinden ayırır.

## Kod

| Yer | Görev |
|---|---|
| `src/model.rs` | Geometri çekirdeği: köşe/kenar/yüzey, bölme, it/çek, silme, dönüştürme |
| `src/doc.rs` | Gruplar, bileşenler, dosya biçimi |
| `src/note.rs`, `tags.rs`, `fonts.rs` | Kılavuz, ölçü ve metinler; etiketler; yazı tiplerinden harf çizgileri |
| `src/section.rs` | Kesit düzlemleri: kesit çizgileri ve dolgusu |
| `src/frame.rs`, `geom.rs` | Yerel ve dünya koordinatları; düzlem, ışın, üçgenleme |
| `src/render.rs`, `gl.rs`, `camera.rs` | Çizilecek sahne, OpenGL, kamera |
| `src/look.rs`, `sun.rs`, `page.rs` | Stil, gölge, sis; güneş; kayıtlı sahneler |
| `src/app/` | Araçlar, yakalama, menüler, paneller |
| `src/material.rs` | Malzemeler, resimler ve yüzeydeki yerleri |
| `src/import.rs`, `export.rs` | Başka programların dosyaları |
| `src/units.rs`, `icons.rs` | Birimler, simge çizimi |

Ayrıntılar, yeni araç ya da panel ekleme: [docs/MIMARI.md](docs/MIMARI.md).

```sh
cargo test                                            # testler
cargo test --release -- --ignored --nocapture speed   # hız ölçümü
```

## Henüz yok

`.skp` dosyası yazma. Okurken alınmayanlar: çap ve yarıçap ölçüleri, serbest 3B çizgiler, dinamik bileşenlerin
kuralları; perspektifle gerilmiş dokular yaklaşık gelir, TIFF, TGA ve GIF dokuların yalnızca rengi kalır.

## Lisans

SketchDown [MIT Lisansı](LICENSE) ile dağıtılır. Üçüncü taraf kütüphaneleri ve [SKP test dosyaları](src/import/skp/samples/README.md) kendi lisanslarına tabidir.

---

SketchUp, Trimble Inc.'in ticari markasıdır. Bu proje Trimble ile bağlantılı değildir ve onun tarafından onaylanmamıştır.
