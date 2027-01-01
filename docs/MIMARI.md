# Mimari

## Nerede ne var

| Yer | İçerik |
|---|---|
| `src/model.rs` | Çekirdek. Tek bir `Model`: birleşik köşeler, kenarlar, delikli düzlemsel yüzeyler. Arayüzü bilmez. |
| `src/doc.rs` | `Doc`: tanımlar (`Def`), örnekleri (`Inst { def, xf }`) ve düzenlenmekte olan tanım. Dosya biçimi. |
| `src/doc/clip.rs` | `Clip`: kopyalanan parça. `Doc::copy` / `Doc::paste`; bileşenler dosyalar arasında `Def::id` ile tanınır. |
| `src/doc/paint.rs`, `tree.rs` | Belgenin malzemeleri; belgenin tanım ağacı olarak görünüşü (`Doc::tree`, dışa aktarma için) ve tanımlardan belge kurma (`assemble`, `bring_in`). |
| `src/material.rs`, `material/` | `Paint` (renk ya da malzeme + resmin yeri `Uv`), `Material`, denetlenerek açılan `Picture`, hazır malzemeler (`stock.rs`). |
| `src/export.rs`, `export/` | Her biçim bir dosya: `write(&Tree, …)`. Ortak parçalar (`Coats`, üçgenler, düz normaller) `export.rs` içinde. |
| `src/import.rs`, `import/` | Her biçim bir okuyucu: bayt → `Raw`. `build.rs` ondan belge kurar: kaynaştırma, yön, düzlem birleştirme. |
| `src/import/skp.rs`, `skp/` | SketchUp dosyaları, `openskp` ayrıştırıcısıyla ayrı süreçte: `worker.rs` süreç ve iletileri, `container.rs` ayrıştırıcının çevresindeki onarım ve denetimler, `build.rs`, `paint.rs`, `views.rs` belgeye çevirme. |
| `src/doc/whole.rs` | `Whole`: geometrisi, notları, kesitleri, etiketleriyle hazır tanımlardan belge; başka belgeye katılanın etiketleri ve notları. |
| `src/model/build.rs`, `skin.rs` | Hazır köşe/kenar/yüzeylerden `Model`; resimlerin yüzeyle birlikte hareketi. |
| `src/gl/shot.rs` | Görünümün istenen boyda resmi. |
| `src/doc/intersect.rs`, `solids.rs`, `inspect.rs` | Yüzeyleri kesiştirme, gruplar üzerinde katı işlemleri, katı denetimi. |
| `src/section.rs`, `src/doc/sections.rs` | Kesit düzlemi, kesit çizgisi ve dolgusu; düzlemlerin belgedeki yeri. |
| `src/render/follow.rs` | Çok örnekli görünümü güncellemek: değişmeyen parçalar yerinde kalır ya da kopyalanır, ekran kartına yalnız değişen aralık gider. |
| `src/render/cut.rs` | `Scene`'i kesit düzlemlerinde kesmek, düzlemleri çizmek. |
| `src/note.rs`, `src/doc/notes.rs` | `Note`: kılavuz, ölçü, metin. Uçları (`Anchor`) modelin köşelerine tutunur; `Doc::relink` her işlemden sonra günceller. |
| `src/tags.rs`, `src/doc/organise.rs` | Etiketler ve klasörleri; ağaçta taşıma, kilit, eksenler, ölçekleme, sahnelerin gizlediklerini saklaması. |
| `src/fonts.rs`, `src/model/letters.rs` | Yazı tiplerini bulmak ve harflerin çizgileri; onlardan delikli, kapalı gövde. |
| `src/offset.rs` | 2B öteleme: `region` (delikli bölge) ve `chain` (açık zincir). Modeli bilmez. |
| `src/fold.rs` | Taşınan köşelerin, komşu yüzeyleri katlamadan gidebileceği yönler. |
| `src/frame.rs` | `Frame`: düzenlenen grubun koordinatları ile dünya arasındaki dönüşüm. |
| `src/render.rs` | `Scene`: dünya koordinatlarında üçgen ve çizgiler, seçim ışını. OpenGL bilmez. |
| `src/gl.rs` | `Renderer` ve gölgelendiriciler. Bir karenin tamamı `View` içinde gelir; OpenGL 3.3 ve GLES 3. |
| `src/camera.rs` | `Camera`: paralel, perspektif, iki noktalı izdüşüm; `project`, `ray`, `sight`. |
| `src/look.rs`, `sun.rs` | `Look`: stil, gölge ve sis ayarları; güneşin konumu. |
| `src/page.rs`, `src/app/pages.rs` | `Page`: arayüzdeki "sahne" (kamera + görünüş); sekmeler, geçiş, oynatma. |
| `src/settings.rs` | Çalışmalar arasında hatırlananlar (dil, birim, stil, pencere). |
| `src/app/mod.rs` | `App`: bütün durum. |
| `src/app/tools/` | Her araç bir dosya. `mod.rs`: `Tool` arayüzü ve `TOOLS` tablosu. |
| `src/app/commands.rs` | Araç dışındaki her komut: menüler, sağ tık menüsü, kısayollar. |
| `src/app/shortcuts.rs`, `ui/keys.rs` | `Keymap`: hangi tuş ne yapar, kullanıcının değiştirdikleri; kısayol listesi ve penceresi. |
| `src/app/entities.rs`, `model/edges.rs` | Sağ tık menüsünün kenar, yüzey ve grup komutları; kenar bölme, kaynatma, yüzey yönlendirme. |
| `src/app/nav.rs`, `views.rs` | Kamerayı hareket ettirmek; Görünüm ve Kamera menüleri. |
| `src/app/ui/` | Menü çubuğu, araç çubuğu, yan panel (`panels/`), durum çubuğu, iletişim kutuları. |
| `src/quick.rs` | Hızlı karma tablo (`Map`), numara kümesi (`Marks`), kutu ve nokta ızgaraları (`Boxes`, `Spots`). |
| `src/model/store.rs`, `beside.rs` | `Store`: kopyaları bloklarını paylaşan liste, geri alma adımı yalnız değişeni tutar; `Beside`: kenarların yanındaki yüzeyler, değişene kadar saklanır. |
| `src/model/same.rs`, `src/app/speed.rs` | İki sürümü rastgele işlemlerle karşılaştırma (`digests`) ve ölçümler (`speed_*`); ikisi de `--ignored` ile çalışır. |
| `src/model/push.rs` | İt/çek: `push(yüzey, mesafe, Pull::{Move, Keep, Stretch})`; kapalı kabuklar, engeller, `tidy`. |
| `src/model/sweep.rs` | Yol izleme: `Path` ve `follow(profil, yol, xf)`. |
| `src/model/corner.rs`, `settle.rs` | Köşe yuvarlama; taşınınca üst üste gelen yüzeylerin birleşmesi. |
| `src/model/cross.rs` | Yüzey/yüzey kesişimi: `meet` iki yüzeyin ortak parçalarını verir, `Graph` onları ortak noktalarda böler. |
| `src/model/solid.rs` | Katı mı (`flaw`), iki katının birleşimi, farkı, kesişimi (`combine`). |
| `src/model/entity.rs` | Birlikte davranan parçalar: eğriler (`Edge::group`), yumuşak yüzeyler; gizleme ve yumuşatma. |
| `src/app/snap.rs` | Yakalama ve seçme: işaretçi neyi gösteriyor. |
| `src/app/infer.rs` | Çıkarımın hatırladığı referanslar, kilitler ve önerdiği doğrular. |
| `src/app/marks.rs` | Çıkarımın gösterimi: işaretler, noktalı kılavuzlar, kilit. |
| `src/app/selection.rs`, `visibility.rs` | Seçim ve bütün olarak seçilen birimler (`unit_at`); gizleme ve yumuşatma komutları. |
| `src/app/grab.rs` | Taşı, döndür, ölçekle gibi araçların tuttuğu geometri; canlı önizleme ve kopyalama. |
| `src/app/cage.rs` | `Cage`: seçimin kutusu; ölçekleme, aynalama ve taşımanın tutamaçları. |
| `src/app/cutting.rs`, `sections.rs`, `inspector.rs` | Kesiştirme ve katı menüleri; kesit komutları ve adlandırma; katı denetimi penceresi. |
| `src/app/notes.rs`, `organise.rs` | Ölçü ve metinlerin çizimi, seçilmesi, yazılması; etiket, ağaç ve birim komutları. |
| `src/app/clipboard.rs` | Kes, kopyala, yapıştır, yerine yapıştır komutları. |
| `src/app/tools/shape.rs`, `still.rs` | Çizim araçlarının ortak başlangıcı, `Arc` ve ölçü çözümleme; önizleme sürerken işlemden önceki belge. |
| `src/app/tools/entry.rs` | Yazılan diziler (`5x`, `/5`), açılar ve oranlar. |
| `src/app/files.rs`, `recovery.rs` | Açma, kaydetme, son açılanlar; kaydedilmemiş çalışmanın kopyası ve çökmeden sonra kurtarma. |
| `src/app/exports.rs`, `imports.rs` | Dışa ve içe aktarma menüleri, pencereleri; sürüklenip bırakılan dosyalar. |
| `src/app/sketchup.rs` | `.skp` açma ve içe aktarma, sonundaki döküm. |
| `src/app/materials.rs`, `tools/skin.rs` | Malzeme seçme ve değiştirme; iğnelerle doku yerleştirme. |
| `src/app/history.rs` | Belge değişikliği, geri alma, son değeri yeniden yazma. |
| `src/app/input.rs`, `viewport.rs` | Klavye ve fare akışı; 3B görünüm ve çizim yardımcıları. |
| `src/app/tests.rs`, `view_tests.rs` | Araçları penceresiz süren testler (`App::headless()`). |

## Koordinatlar

- Bir grup düzenlenirken araçlar yalnızca o grubun `Model`'ini, **grubun kendi koordinatlarında** görür.
  `e.snap.p`, `app.on_plane`, `app.along_line` yereldir; `app.seg`, `app.project` yerel nokta alır.
- Kamera, `Scene` ve ışınlar **her zaman dünyadadır**. Bu yüzden gruba girip çıkınca görüntü yerinden oynamaz.
- Kullanıcının gördüğü ve yazdığı uzunluklar **dünya** uzunluğudur:
  göstermek için `app.dist(a, b)` ya da `frame.len(v)`, yazılanı uygulamak için `frame.along(yön, uzunluk)`.
- Normaller matrisle değil `frame.normal` / `normal_matrix` ile taşınır (ters-devrik). Aynalı dönüşümde
  üçgen yönü ters döner: `Model::transform`, `Scene::add` ve `export` bunu düzeltir.
- Paralel izdüşümde gözün **uzaklığı anlamsızdır** (`App::steady` onu modelin önüne çeker). Ekranda sabit boyda
  bir şey için `camera.span(nokta, rect, piksel)`, görünürlük için `camera.sight(p)` kullan; `eye.distance(p)` kullanma.
- `EPS` (köşe birleştirme) o anki modelin yerel birimindedir.

## Araç eklemek

1. `src/app/tools/arac.rs` dosyasını yaz: bir `pub static INFO: ToolInfo` (Türkçe/İngilizce ad, tuş, simge,
   `make`) ve `Tool` uygulayan bir yapı. En kısa örnekler: `paint.rs`, `measure.rs`.
2. `tools/mod.rs` içine `mod arac;` ve `TOOLS` tablosunda istediğin bölüme `&arac::INFO` ekle.

Araç çubuğu, kısayol, yardım penceresi ve ipucu satırı kendiliğinden gelir. Simge 24 × 24'lük alanda
`Icon` yardımcılarıyla (`line`, `fill`, `dot`, …) çizilir.

- Araç nesnesi uygulama boyunca yaşar; kenar sayısı gibi ayarlar düz alan olabilir.
- `busy()` ilk ve son tık arasında `true` döndürmeli. `cancel` belgeyi eski hâline getirip aracı boşa almalı.
- Tek adımlık değişiklik: `app.edit(|m| …)` (model) ya da `app.edit_doc(|d| …)`.
- Canlı önizleme: başta `app.doc.clone()` sakla, her harekette ondan yeniden üret, `app.touch_model()` çağır;
  bitince `app.commit(base)`, vazgeçince `app.restore(base)`. Seçimi dönüştüren araçlar bunun yerine
  `Grab` kullanır: `Grab::under`, `set(app, DAffine3)`, `finish`, `abandon`, `toggle_copy`.
  Önizleme `Model::drag` ile yapılır, üst üste gelen yüzeyler ancak `finish` ile birleşir.
  Diziler için `place(app, &[DAffine3])` her dönüşüme bir kopya koyar; `again` aynısını yeniden yazılan değerle yapar.
- `shift` basılınca, `alt` başka tuş ya da tıkla birleşmeden bırakılınca çağrılır; `ctrl` işlem sürerken
  basılınca, işlem yokken Alt gibi bırakılınca. `arrow(app, eksen)` ok tuşunu araca verir; `false` dönerse eksen kilitlenir.
- `chosen` araç her seçildiğinde çağrılır. `segments(±1)` Ctrl + / Ctrl − ile yeni kenar sayısını verir; biten işlem
  `24s` yazılmış gibi yenilenir.
- `tick` her karede çağrılır; basılı tutulan fareyle sürekli hareket (yürüme) için `true` döndürüp yeni kare iste.
- `snapping()` yakalamanın başlangıç noktasını, eksen önerisini ve yok sayılacak geometriyi bildirir.
  `axes: true` olan araçta eksen, paralel, dik, uzantı önerileri ve bütün kilitler kendiliğinden çalışır;
  `e.snap.p` zaten kilitli doğrunun üzerindedir.
- Düzlemde çalışan araç noktayı `app.onto(e, &düzlem)` ile alır; düzlemin normalini oklar ve aşağı ok
  (`app.lock_normal()`) ya da Shift (`e.snap.n`) belirler.
- Üzerine tıklanan şey `app.unit_at(e.pos)` ile bütün olarak alınır (eğri, yumuşak yüzey) ve `tint_unit` ile boyanır.
  `m.draw(segs, true)` çağrısı her seferinde bir eğri yapar; ayrı eğriler ayrı çağrılmalıdır.
- `m.draw_polygon(segs)` köşeli ama tek parça bir şekil çizer: `group > 0`, `curve` ise `false`. İtilince kenarları keskin kalır.
- Ölçüyü `app.measured(p, e, metin)` ile göster: işaretçinin yanına ve ölçü kutusuna yazılır. `measure()` kutunun adını verir.
- Seçili yüzey ve gruplar aynı yerdeki başka yüzeylerin önünde çizilir (`render::HELD`); taşırken şerit görünmez.
- Yazılan `[x;y;z]` ve `<x;y;z>` için `app.coordinates(text, from)` kullanılır.

### Bitmiş işlemin değerini yeniden yazmak

İşlem bittikten sonra yazılan ölçü o işleme gider ve onu **aynı geri alma adımı** olarak değiştirir:

1. Araç, `commit`/`edit` hemen ardından parametrelerini saklar ve `app.offer_retype()` çağırır.
2. Yeni değer yazılıp Enter'a basılınca `App::retype` belgeyi işlemden önceki hâline döndürür ve ham metinle
   aracın `retyped(app, text)` yöntemini çağırır.
3. Araç işlemi yeni değerle baştan yapar, yine `commit` ve `offer_retype` ile bitirir, `true` döndürür.
   `false` dönerse bitmiş işlem olduğu gibi kalır.

Metin yorumlanmadan gelir; `3x`, `/3` gibi dizi girişleri de buradan geçer (`Array::parse`). Başka her değişiklik, yeni tık,
geri alma, araç değişimi, Esc ve dosya işlemi teklifi düşürür. Çizgi zinciri sürerken işaretçi son noktadan
ayrılmadıysa yazılan uzunluk da son parçaya uygulanır.

## Panel eklemek

`src/app/ui/panels/panelim.rs` içinde bir `pub static SECTION: Section` (ad, `visible`, `show`) tanımla;
`panels/mod.rs` içine `pub mod panelim;`, `ui/side.rs` içindeki `SECTIONS` listesine bir satır ekle.
Pencere menüsündeki açma/kapama kendiliğinden gelir; başta katlı dursun istiyorsan `FOLDED` listesine de yaz.

## Menü öğesi ya da kısayol eklemek

`commands.rs` içinde bir `command!(…)` satırı yaz (adlar, kısayollar, ne zaman etkin, ne yapar) ve
`MENUS` ya da `CONTEXT` içine `Cmd(&ADI)` ekle. Açık/kapalı durumu olan komutlar `toggle!(…)` ile yazılır ve
menüde işaretlenir; `Entry::Sub(&Menu { … })` alt menü, `Entry::Tool(&INFO)` bir aracı koyar. Kısayol kendiliğinden çalışır. Tuşlar
çakışmamalı, aynı menüde iki komut aynı İngilizce adı taşımamalı; bunu bir test denetler. Varsayılan kısayolu olan komutta `enabled`
koşuluna bakılmaz, işlev boş seçime dayanmalı.

`keys` ve `key` yalnızca varsayılandır. O anki tuşu `app.key_of(Action::Cmd(&ADI))` verir; kullanıcının değiştirdikleri
ayarlarda "Menü/İngilizce ad" ile durur, bu yüzden adı değişen komut kısayolunu yitirir. Menü çubuğunda olmayan
komutlar kısayol alabilsin diye `ELSEWHERE` içine yazılır.

## Görünüş

- `Scene` yalnızca model, seçim ya da dış hat ayarı değişince yeniden kurulur; kamera hareketi GPU'ya yalnızca
  `View`'i yollar. Dış hatlar, kenar başına saklanan iki yüzey normalinden gölgelendiricide seçilir.
- Gölge haritası yalnızca gölge açıkken ve sahne ya da güneş değişince çizilir; kapatılınca dokusu bırakılır.
- Yeni bir stil ayarı: `look.rs` içinde `Style` alanı (eksik ya da bozuk değer varsayılana döner), `panels/styles.rs`
  içinde bir satır, `gl.rs` içinde kullanımı. Stil hem dosyada hem ayarlarda saklanır; sürüm artırmak gerekmez.

## Malzemeler

- Yüzeyde ve örnekte `Option<Paint>` durur. `Uv` konumun iki doğrusal işlevidir ve resim üzerindeki yeri **metre** olarak
  verir; yüzey taşınınca `Paint::moved` ile birlikte taşınır. Yokluğu eksenlere hizalı demektir.
  Bir modelin eksenlerini değiştiren işlem önce `Doc::pinned` çağırmalı, yoksa resimler yerinden oynar.
- Resimler dosyada PNG/JPEG olarak gömülüdür; `Picture::new` dışında hiçbir yerde açılmaz, sınırlar oradadır.
- Saydam yüzeyler ayrı listededir, uzaktan yakına sıralanıp en son çizilir.

## Dosya biçimi eklemek

- **Okuyucu** güvenilmez veriyle çalışır: sayılara, sıra numaralarına ve iç içe geçmeye güvenme, `Progress::at` ile ilerlemeyi
  bildir (vazgeçme de oradan gelir), atlananı `Raw::skip` ile say. Yan dosyalar yalnızca `Beside::read` ile okunur.
  `import/tests.rs` içindeki bozuk dosya sınamasına bir örnek ekle; `FUZZ=5000 cargo test damaged` uzun sürer.
- **Yazıcı** `Tree` üzerinde gezer; düğümler tanım başına birdir, renk mirası çözülmüştür. Gidiş dönüş sınaması aynı dosyada.
- Kaydedilmemiş her değişiklik `App::unsaved_change` çağırmalı (`commit` bunu yapar); kurtarma kopyası buna bakar.

## SketchUp dosyaları

- Ayrıştırma programın kendisinin `--read-skp <dosya>` ile başlatılan kopyasında olur; `main` her şeyden önce
  `worker::serve` çağırır. Süre, bellek (`Bounded` ayırıcısı, sınır yalnızca o süreçte) ve boyut sınırları `worker.rs` ve
  `skp.rs` başındadır. Belge JSON olarak döner ve `Doc::from_json` denetiminden geçer; süreç çökse de program sürer.
- Gelen her şey `Report` içinde sayılır, alınamayan ya da değişen `Loss` ile bildirilir; yeni bir `Loss` için
  `app/sketchup.rs` içinde açıklaması gerekir.
- Bir yüzün hangi yanının malzemesinin alınacağına yalnızca `Paints::face` karar verir.
- `container.rs`, `openskp` 1.11'in yanlış okuduğu JPEG önizlemeli dosyaları onarır. Sürüm yükseltirken bu onarımın hâlâ
  gerekip gerekmediğini ve `skp/tests.rs` sınamalarını denetle; sürüm bu yüzden `=` ile sabittir.
- 2020 ve öncesinin dosyaları baştan sona sırayla okunur: okunamayan bir kayıt sonrasını kaybettirir ve bu her zaman
  anlaşılamaz. Uyarı bu yüzden o dosyaların hepsinde görünür.

## Ölçüler, kılavuzlar, metinler

- Bir `Anchor` son bilinen yerini (`p`) ve neye tutunduğunu (`Hold`: gruplardan geçen yol + köşeler) saklar. Belgedeki `p`
  eski olabilir; göstermeden önce `doc.note_placed(tanım, &not)` ile güncelini al.
- Bir köşeyi başka köşeye dönüştüren çekirdek işlemi bunu `Model::welded` içine yazmalı, yoksa ölçü bağını yitirir.
- Yazı ekranda çizilir (`Scene::signs` → `paint_signs`), çizgiler modelle birlikte. Kesilip atılana tutunan ölçü gösterilmez.

## Etiketler ve eksenler

- Bir şeyin görünüp görünmediğini `app.sees_face`, `sees_inst`, `sees_note`, `sees_section` söyler: gizleme ve etiket birlikte.
  Belgede gezerken `look.hidden` yanında `look.off`'a da bak.
- Eksenleri değiştirmek dünyada hiçbir şeyi oynatmaz: düzenlenen tanım yeni koordinatlarda yazılır, `Doc::root` (ya da
  örneklerin `xf`'i) karşılığını alır. Dünyaya geçişte `DAffine3::IDENTITY` değil `doc.xf()` / `doc.root()` ile başla.

- Yeni çizilenlerin etiketi `app.current_tag()`'dir. Kenar ve yüzeylere `Model::ink` ile kendiliğinden geçer
  (`App::touch` günceller); örnek, not ve kesit ekleyen kod kendisi verir. Yapıştırılan ve dağıtılan kendi etiketini korur.
- Küçük parçalar hâlinde gelen değişiklik (ad yazmak, renk seçmek) `app.edit_on(Ongoing::…, |d| …)` ile tek geri alma adımı olur.
- `Page::axes` sahnenin eksenleridir; sahneye geçince `Doc::set_root` ile yerine konur.

## Kesitler

- Her `Def`'in kendi `Sections`'ı vardır; düzenlenen tanımınki `doc.sections`'tadır. En çok biri keser (`active`).
  Bir düzlem kendi grubunu ve içindekileri keser: `Look::cuts` yukarıdan aşağı biriken dünya düzlemleridir.
- Kesme gölgelendiricide değil `Scene::add` içinde yapılır. Böylece seçme, yakalama, gölge ve çizim aynı şeyi görür.
  Modelin kendisine bakan kod (`app.doc.model`) kesilen kısmı da görür; gerekirse `app.cut_away(dünya noktası)` ile ele.
- Dolgu yalnızca kapanan çizgiler içindir. Arkasını örter ve yakalanır ama kendisi seçilmez (`Item::Outside`; kapalı grupta grubun kendisi). Her model ayrı ayrı doldurulur.
  Dosya biçimleri kesite bakmadan bütün modeli yazar; PNG ekranda görüneni.
- `Page::cuts` kesen düzlemlerin numaralarıdır (`Section::id`, belgede tektir; kopyalanan grup yenilerini alır).

## Katı işlemleri

- `solid::combine` iki yüzeyi kesişim çizgilerinden böler, her bölgeyi içeride, dışarıda ya da çakışık diye ayırır.
  Sonucun kapalılığını ve hacim sınırlarını denetler, tutmazsa başka toleransla yeniden dener; hiçbiri tutmazsa hata verir,
  açık bir sonuç döndürmez.
- Gruplar ortak bir çerçeveye taşınıp işlenir; sonuç asıl grubun dönüşünü korur, ölçeğini korumaz.

## Çekirdek işlemi eklemek

`impl Model` içine yaz ve aynı dosyada sına; `solid(&m, hacim)` kapalılığı, yönü ve hacmi denetler.

- Kenar eklemek için `insert_segment`, düzlemdeki yüzeyleri yeniden kurmak için `replan` kullan; kesişme,
  birleşme ve delikler böylece doğru kalır. Sonunda `sweep_orphans`.
- Köşe taşıyan her şey `transform` üzerinden geçsin: kaynaştırma, normal, aynalama ve katlama orada.
- Uzunluk parametreleri modelin yerel birimindedir; dünya uzunluğunu araç çevirir.
- Dosya biçimi değişirse `doc.rs` içindeki sürümü artır, eski sürümleri okumayı sürdür ve sına.

Bütün metinler Türkçe/İngilizce çift olarak verilir: `app.t("Türkçe", "English")`.
