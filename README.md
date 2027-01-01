# sketch-down

SketchUp tarzı, Rust ile yazılmış hızlı ve hafif bir 3B modelleme programı.
Çiz, yüzey kendiliğinden oluşsun; it/çek, hacme dönüşsün.

*A fast, lightweight SketchUp-style push/pull modeler in Rust. The UI is available in English (Ayarlar → English).*

![Ekran görüntüsü](docs/ekran.png)

## Çalıştırma

```sh
cargo run --release              # boş model
cargo run --release -- ev.skd    # dosya aç
```

[Rust](https://rustup.rs) 1.95+ ve OpenGL 3.3 gerekir.

## Araçlar

| Tuş | Araç | |
|---|---|---|
| Boşluk | Seç | Çift tık: kenarlarıyla, üç tık: bağlı her şey, sürükle: kutu |
| L | Çizgi | Kapanan düzlemsel döngüler yüzey olur, yüzey üstündeki çizgi onu böler |
| R / C | Dikdörtgen / Daire | Yüzeylerin üzerine de çizilir |
| P | İt/Çek | Hacim, cep, delik; çift tık son mesafeyi tekrarlar |
| M | Taşı | Seçim, köşe, kenar ya da yüzey; taşırken Ctrl: kopyala |
| E / B / T | Silgi / Boya / Ölç | |
| G / Ctrl+G | Bileşen / Grup yap | Çift tık: içini düzenle, Esc: çık, Ctrl+Shift+G: dağıt |
| Q / S / F | Döndür / Ölçekle / Ofset | Aynala araç çubuğunda |
| O / H / Z | Yörünge / Kaydır / Yakınlaştır | Z'de yaz: `35` derece ya da `50mm`; Shift+Z: tümünü göster |

- **Kamera:** orta ya da sağ tuşla sürükle: döndür, Shift ile: kaydır, tekerlek: yakınlaş.
  Kamera menüsünde standart görünümler, paralel ve iki noktalı perspektif, önceki görünüm, yürüme ve etrafa bakma.
- **Görünüş:** sağdaki Stiller panelinde hazır stiller, röntgen, tel kafes, kenar ayarları (K: arka kenarlar);
  Gölgeler panelinde tarih, saat ve konuma göre güneş; Sis.
- **Sahneler:** kamera ve görünüşü sekme olarak saklar; Page Up / Page Down ile gez, oynat.
- **Tam ölçü:** işlem sırasında yazıp Enter'a bas: `2,5` · `250cm` · dikdörtgende `3;4` · dairede `36s` (kenar sayısı).
  İşlem bittikten sonra da yeni bir ölçü yazıp düzeltebilirsin; başka bir işleme ya da araca geçene kadar geçerlidir.
- **Eksen kilidi:** → X, ← Y, ↑ Z.
- **Dosyalar:** `.skd` (JSON) kaydeder; STL (mm) ve OBJ olarak dışa aktarır.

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
| `src/frame.rs`, `geom.rs` | Yerel ve dünya koordinatları; düzlem, ışın, üçgenleme |
| `src/render.rs`, `gl.rs`, `camera.rs` | Çizilecek sahne, OpenGL, kamera |
| `src/look.rs`, `sun.rs`, `page.rs` | Stil, gölge, sis; güneş; kayıtlı sahneler |
| `src/app/` | Araçlar, yakalama, menüler, paneller |
| `src/units.rs`, `export.rs`, `icons.rs` | Birimler, dışa aktarma, simge çizimi |

Ayrıntılar, yeni araç ya da panel ekleme: [docs/MIMARI.md](docs/MIMARI.md).

```sh
cargo test                                            # testler
cargo test --release -- --ignored --nocapture speed   # hız ölçümü
```

## Henüz yok

Yay, doku, `.skp` içe aktarma.
