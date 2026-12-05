# kwm'i deneme

Bu belge, her aşamanın sonunda kwm'i elle denemek için. Kod yazmak gerekmiyor; yalnızca terminalde birkaç komut.

## Aşama 1: Plasma içinde pencere olarak

### Başlatma

```sh
cd ~/Projects/kwm
scripts/run
```

`scripts/run` önceki derlemeyi yeniden kullanır: kod değişmediyse kwm hemen açılır, değiştiyse birkaç saniyede derlenir. Yalnızca ilk çalıştırma birkaç dakika sürer. `nix run .` da çalışır ama her kod değişikliğinden sonra paketi baştan kurduğu için daha yavaştır (bağımlılıklar önbellekte kaldığından yine de yarım dakikanın altında).

Plasma'nın içinde "kwm" adlı yeni bir pencere açılır. İçi boş ve koyu gridir. Pencereler bu pencerenin içinde açılır.

İç içe çalışırken kısayolların değiştirici tuşu **Alt**'tır. Plasma'nın Meta tuşu kısayolları dışarıdaki Plasma'ya gittiği için kwm Alt'ı kullanır. kwm ileride tek başına bir oturum olarak çalıştığında bu tuş Meta olacak.

### Kısayollar

| Tuş | Ne yapar |
|---|---|
| Alt+Enter | Konsole açar |
| Alt+Q | Odaktaki pencereyi kapatır |
| Alt+H / Alt+L (ya da Alt+← / Alt+→) | Sola / sağa odaklanır |
| Alt+J / Alt+K (ya da Alt+↓ / Alt+↑) | Aynı sütunda aşağı / yukarı odaklanır |
| Alt+Shift+H / Alt+Shift+L | Sütunu sola / sağa taşır |
| Alt+Shift+J / Alt+Shift+K | Pencereyi sütun içinde aşağı / yukarı taşır |
| Alt+[ / Alt+] | Pencereyi soldaki / sağdaki sütuna katar; zaten bir sütunu paylaşıyorsa kendi sütununa ayırır |
| Alt+R | Sütun genişliğini 1/3, 1/2, 2/3 arasında değiştirir |
| Alt+F | Sütunu tam genişlik yapar ya da geri alır |
| Alt+C | Odaktaki sütunu ortaya getirir |
| Alt+- / Alt+= | Sütunu daraltır / genişletir |
| Alt+Home / Alt+End | İlk / son sütuna gider |
| Alt+Shift+E | kwm'i kapatır |

Fareyle bir pencereye tıklamak da o pencereyi odaklar.

Alt+Shift ile başlayan kısayollar, Alt+Shift dil değiştirme ayarı açıkken de çalışır; kwm kendi içindeki dili kısayoldan sonra eski haline getirir. Ancak dışarıdaki Plasma da aynı tuşları gördüğü için onun dili her seferinde değişir. Bu yalnızca iç içe denemede olur; kwm tek başına oturum olduğunda değiştirici tuş Meta olacağı için çakışma kalmaz.

Dışarıdaki dilin değişmemesi için `docs/ic-ice.toml` dosyasındaki kısayollar `~/.config/kwm/config.toml` dosyasına kopyalandı (2026-12-04); bu yüzden kwm'i yalnızca `scripts/run` ile başlatmak yeterli. `--config DOSYA` ile başlatırsan kwm `config.toml` yerine yalnızca o dosyayı okur.

Bu ayarlar Shift'li kısayolları Ctrl'li yapar: Alt+Ctrl+H / L sütunu sola / sağa, Alt+Ctrl+J / K pencereyi aşağı / yukarı taşır, Alt+Ctrl+Q kwm'i kapatır (Alt+Ctrl+E bilgisayarında çeviri kısayolu olduğu için Q seçildi). Diğer kısayollar aynı kalır.

### Kontrol listesi

1. Alt+Enter ile üç Konsole aç. Her biri sağa yeni bir sütun olarak açılmalı; üçüncüsü açılınca görünüm sağa kaymalı.
2. Alt+H ve Alt+L ile sütunlar arasında gez. Odaktaki sütun hep görünür kalmalı.
3. Kwm penceresinin içinde bir Konsole'da `kate &` ve `dolphin &` yaz. İkisi de açılmalı, başlık çubukları olmamalı.
4. Alt+[ ile bir pencereyi soldaki sütuna kat. İki pencere üst üste durmalı. Alt+] ile yeniden ayır.
5. Alt+R ve Alt+F ile genişlikleri değiştir.
6. Kate'te menüleri ve sağ tık menüsünü aç; doğru yerde açılıp kapanmalılar.
7. Konsole'dan Kate'e metin kopyala-yapıştır yap.
8. Kwm penceresini büyütüp küçült; pencereler yeni boyuta uymalı.
9. Alt+Shift+E ile kapat.

### Bilinen eksikler (sonraki aşamalarda)

- Animasyon yok; her şey anında yer değiştiriyor (Aşama 2).
- Odaktaki pencerenin kenarlığı yok (Aşama 2).
- Tek layout var: kaydırmalı. Diğerleri Aşama 2'de.
- X11 uygulamaları iç içe denemede de açılır (Aşama 3.5, xwayland-satellite); `scripts/run` ile başlatınca kendiliğinden gelir.
- Fare imleci içerideki uygulamaya göre değişmiyor.
- İç içe çalışırken Alt+Shift kısayolları dışarıdaki Plasma'nın klavye dilini de değiştiriyor (yukarıya bakın).
- Config dosyası değişince kendiliğinden yeniden okunmuyor; `kwm msg action reload-config` gerekiyor (Aşama 2).

### Ayarlar

İstersen `~/.config/kwm/config.toml` dosyası oluşturabilirsin. Varsayılan ayarlar ve açıklamaları için: `crates/kwm-config/src/default.toml`. Örnek:

```toml
startup = ["konsole"]

[layout]
gap = 12
default_width = 0.66667

[binds]
"Mod+O" = "spawn konsole"
"Mod+Return" = "none"
```

### Komut satırından yönetme

kwm'in içinde açılan her programda `KWM_SOCKET` değişkeni tanımlıdır. Bu yüzden kwm içindeki bir Konsole'da şunlar çalışır:

```sh
~/Projects/kwm/scripts/run msg windows        # pencere listesi
~/Projects/kwm/scripts/run msg action focus-left
~/Projects/kwm/scripts/run msg screenshot ~/kwm.png
```

## Aşama 2 (tamamlandı)

Aşama 2'nin bütün parçaları eklendi. Başlatma aynı: `scripts/run`.

### 2.1: Layout değiştirme, master ve monocle

Artık üç layout var ve pencereler açıkken anında değiştirilebiliyor:

- **scrolling:** Aşama 1'deki kaydırmalı düzen.
- **master:** Solda bir ana pencere, sağda diğerleri üst üste.
- **monocle:** Her seferinde tek pencere, tüm alanı kaplar; diğerleri gizlidir.

| Tuş | Ne yapar |
|---|---|
| Alt+N | Sonraki layout'a geçer |
| Alt+Ctrl+N | Önceki layout'a geçer |
| Alt+S / Alt+T / Alt+M | Doğrudan scrolling / master / monocle |
| Alt+P | master'da odaktaki pencereyi ana alana alır (zaten oradaysa ikinciyle yer değiştirir) |
| Alt+I / Alt+D | master'da ana alandaki pencere sayısını artırır / azaltır |
| Alt+- / Alt+= | master'da ana alanı daraltır / genişletir |

master'da Alt+J / Alt+K sırayla aşağı / yukarı, Alt+H ana alana, Alt+L yığına gider. monocle'da Alt+H / Alt+L önceki / sonraki pencereyi gösterir.

Kontrol listesi:

1. Üç Konsole aç, Alt+T ile master'a geç. İlk açılan solda büyük, diğer ikisi sağda üst üste olmalı.
2. Sağdaki bir pencereye geçip Alt+P'ye bas; o pencere sola geçmeli.
3. Alt+I ile ana alana ikinci pencereyi al, Alt+D ile geri çıkar. Alt+= ile ana alanı genişlet.
4. Alt+M ile monocle'a geç. Yalnızca odaktaki pencere görünmeli; Alt+L ile sıradakine geç.
5. Alt+S ile scrolling'e dön. Pencere sırası master'da bıraktığın gibi olmalı; scrolling'de daha önce ayarladığın sütun genişlikleri geri gelmeli.

Ayar dosyasında `[layout]` altında `default = "master"` yeni çalışma alanının layout'unu, `master_ratio` ve `master_count` master'ın başlangıç değerlerini belirler.

Not: Bir sütunda üst üste duran pencereler scrolling'e dönünce yine birlikte durur; bu yüzden sıra orada yalnızca sütunların izin verdiği kadar korunur.

### 2.2: dwindle ve strip

İki layout daha eklendi; artık beş tane var:

- **dwindle:** Her yeni pencere odaktaki pencerenin alanını ikiye böler. Alan genişse yan yana, uzunsa üst üste böler.
- **strip:** oz-wm tarzı dikey şerit. Her pencere yeni bir satır olarak aşağı eklenir, görünüm odaktaki satırı takip eder. Bir satırda yan yana birden fazla pencere durabilir.

| Tuş | Ne yapar |
|---|---|
| Alt+W | dwindle |
| Alt+V | strip |
| Alt+E | dwindle'da odaktaki pencerenin bulunduğu bölmeyi 90 derece çevirir (yan yana ↔ üst üste) |
| Alt+- / Alt+= | dwindle'da odaktaki pencereyi küçültür / büyütür; strip'te satır yüksekliğini değiştirir |
| Alt+[ / Alt+] | strip'te pencereyi üstteki / alttaki satıra katar; zaten paylaşıyorsa kendi satırına ayırır |
| Alt+R / Alt+F | strip'te satır yüksekliğini hazır oranlar arasında değiştirir / tam yükseklik yapar |

Yön tuşları (Alt+H/J/K/L) dwindle'da ekrandaki konuma göre en yakın pencereye gider; Alt+Ctrl+H/J/K/L (ya da Alt+Shift) o pencereyle yer değiştirir. strip'te Alt+J / Alt+K satırlar arasında, Alt+H / Alt+L aynı satırda gezinir.

Alt+N ile sırayla geçiş artık şöyle: scrolling, strip, master, dwindle, monocle.

Kontrol listesi:

1. Üç Konsole aç, Alt+W ile dwindle'a geç. İlki solda, diğer ikisi sağda üst üste olmalı.
2. Alt+E'ye bas; sağdaki iki pencere yan yana dönmeli. Alt+= ile odaktaki pencere büyümeli.
3. Alt+H/J/K/L ile pencereler arasında gez; odak ekranda baktığın yöne gitmeli.
4. Alt+V ile strip'e geç. Pencereler yarım yükseklikte satırlar olarak alt alta durmalı, en alttaki görünmeli.
5. Alt+[ ile alttaki pencereyi üstteki satıra kat; ikisi yan yana durmalı. Alt+] ile ayır.
6. Alt+R ile satır yüksekliğini değiştir.

### 2.3: Çalışma alanları

kwm'in artık kendi çalışma alanları var; varsayılan 4 tane. Her birinin kendi pencereleri ve kendi layout'u olur, ekranda yalnızca etkin olan görünür. Plasma'nın sanal masaüstlerine bağlanması Aşama 4'te gelecek; şimdilik bunlar kwm'in içinde ayrı.

| Tuş | Ne yapar |
|---|---|
| Alt+1 … Alt+9 | O numaralı çalışma alanına geçer (sayıdan fazlası bir şey yapmaz) |
| Alt+Ctrl+1 … Alt+Ctrl+9 | Odaktaki pencereyi o çalışma alanına gönderir, sen yerinde kalırsın |
| Alt+Page Down / Alt+Page Up | Sonraki / önceki çalışma alanı (başa ya da sona sarmaz) |
| Alt+Ctrl+Page Down / Page Up | Odaktaki pencereyi sonraki / önceki çalışma alanına gönderir |

Tablodaki Alt+Ctrl tuşları `config.toml` dosyana taşınan ayarlarla geçerli; onlar olmadan bunlar Alt+Shift'tir (Plasma'da Mod Super olunca Super+Shift).

Ayarlarda sayıyı ve her çalışma alanının başlangıç layout'unu değiştirebilirsin:

```toml
[workspaces]
count = 6
layouts = ["scrolling", "master", "dwindle"]
```

Listede olmayanlar `[layout] default` ile başlar.

Komut satırından: `kwm msg workspaces` çalışma alanlarını, layout'larını ve içindeki pencereleri gösterir (etkin olan ve odaktaki pencere `*` ile). `kwm msg windows` artık her pencerenin hangi çalışma alanında olduğunu da yazar (`ws2` gibi).

Kontrol listesi:

1. İki Konsole aç. Alt+2'ye bas; ekran boşalmalı.
2. Burada bir Konsole aç, Alt+T ile master'a geç. Alt+1'e dönünce ilk iki pencere eski düzeninde durmalı; Alt+2'ye dönünce oradaki master'da kalmalı.
3. Alt+2'deyken Alt+Ctrl+1'e bas; pencere gitmeli, ekran boşalmalı. Alt+1'de üç pencere görünmeli.
4. Alt+Page Down / Page Up ile çalışma alanları arasında gez.
5. Boş bir çalışma alanındayken yazı yaz; hiçbir pencereye gitmemeli. Geri dönünce odak eski pencerede olmalı.

### 2.4: Kayan pencereler ve pencere kuralları

Artık pencereler döşenmek yerine "kayan" (floating) da olabiliyor. Kayan pencereler her çalışma alanında döşenmiş pencerelerin üstündeki ayrı bir katmanda durur ve serbestçe taşınabilir.

- Diyaloglar (bir ana penceresi olanlar, örneğin "Farklı kaydet") ve boyutu sabit pencereler kendiliğinden kayan açılır.
- Kayan bir pencere ilk açıldığında ekranın ortasına gelir.

| Tuş | Ne yapar |
|---|---|
| Alt+G | Odaktaki pencereyi kayan yapar ya da yeniden döşer. Geri kayan yapınca son durduğu yere döner |
| Alt+B | Odağı kayan pencereler ile döşenmiş pencereler arasında değiştirir |
| Alt + sol tıkla sürükle | Kayan pencereyi taşır |
| Alt + sağ tıkla sürükle | Kayan pencereyi en yakın köşesinden boyutlandırır |
| Alt+H/J/K/L | Kayan pencerede: o yöndeki kayan pencereye geçer |
| Alt+Ctrl+H/J/K/L | Kayan pencerede: pencereyi 40 piksel kaydırır |
| Alt+- / Alt+= | Kayan pencerede: küçültür / büyütür |
| Alt+C | Kayan pencerede: ortalar |

Pencere kuralları ayar dosyasına `[[rules]]` olarak yazılır ve pencere açılırken uygulanır. `app_id` ve `title` düzenli ifadedir (regex); verilenlerin hepsi tutmalıdır. Birden fazla kural tutarsa sonraki öncekini ezer.

```toml
[[rules]]
app_id = "^org\\.kde\\.kcalc$"
floating = true
width = 400
height = 500

[[rules]]
app_id = "^org\\.kde\\.dolphin$"
workspace = 2

[[rules]]
title = "Resim içinde resim"
floating = true
```

Bir pencerenin `app_id`'sini öğrenmek için kwm içindeki bir terminalde `~/Projects/kwm/scripts/run msg windows` yaz. Kayan pencereler listede `(floating)` diye görünür.

Kontrol listesi:

1. İki Konsole aç. Birindeyken Alt+G'ye bas; pencere ortada, diğerinin üstünde durmalı.
2. Alt'ı basılı tutup sol tıkla sürükle; pencere fareyle gitmeli. Sağ tıkla bir köşeden sürükle; o köşeden boyutlanmalı.
3. Alt+B ile döşenmiş pencereye geç, tekrar Alt+B ile kayan pencereye dön.
4. Kayan penceredeyken Alt+G'ye bas; döşenmiş düzene geri girmeli. Bir daha Alt+G'ye basınca az önce bıraktığın yere dönmeli.
5. Kate ya da başka bir programda "Farklı kaydet" gibi bir diyalog aç; kendiliğinden kayan ve ortada açılmalı.
6. Ayar dosyasına bir kural yaz (örneğin Konsole'u `workspace = 2` ile), kwm'i yeniden başlat, Konsole aç; 2. çalışma alanında açılmalı.
7. Kayan bir pencereyi Alt+Ctrl+2 ile başka çalışma alanına gönder; orada da kayan kalmalı.

#### Döşenmiş pencereleri fareyle yönetme

Alt'ı basılı tutarak fareyle döşenmiş pencereleri de yönetebilirsin:

| Fare | Ne yapar |
|---|---|
| Alt + sol tıkla sürükle | Pencere fareyi takip eder; bıraktığın yerdeki pencereyle yer değiştirir. Boş yere bırakırsan yerine döner |
| Alt + sağ tıkla sürükle | Pencereyi tuttuğun köşeye doğru büyütür ya da küçültür |

Boyutlandırma niri'deki gibi çalışır: sürüklerken görünüm kaymaz, sütunun (strip'te satırın) başladığı kenar yerinde kalır ve yalnızca boyut değişir; bırakınca görünüm pencereyi tam gösterecek şekilde yerleşir. Boyutlandırma her layout'ta farklı bir şeyi değiştirir: scrolling'de sütun genişliğini, strip'te satır yüksekliğini, master'da ana alanın genişliğini ve dikey sürükleyince aynı sütundaki komşusuyla arasındaki sınırı, dwindle'da pencerenin bulunduğu bölmeleri (köşeden tutunca iki yönde birden). monocle'da boyutlandırılacak bir şey yoktur.

Kontrol listesi:

1. Üç Konsole aç. Alt + sol tıkla birini sürükle; pencere fareyi takip etmeli. Başka bir pencerenin üstüne bırak; ikisi yer değiştirmeli.
2. Alt + sağ tıkla bir pencereyi sağ kenarına yakın yerden tutup sağa sürükle; genişlemeli.
3. Aynı şeyleri Alt+T (master), Alt+W (dwindle) ve Alt+V (strip) ile dene. dwindle'da bir köşeden tutup çapraz sürükleyince hem genişlik hem yükseklik değişmeli.

### 2.5: Geri alma

Her çalışma alanı, düzeninde yaptığın son 50 değişikliği hatırlar ve geri alabilir.

| Tuş | Ne yapar |
|---|---|
| Alt+Z | Son değişikliği geri alır |
| Alt+Ctrl+Z | Geri aldığını yeniden yapar (ayarlarında; varsayılanı Alt+Shift+Z) |

Geri alınabilenler: pencereleri taşımak, sütuna katmak ya da ayırmak, genişlik ve oran ayarları, layout değiştirmek, kayan yapmak ve fareyle sürüklemek. Bir fare sürüklemesi, ne kadar uzun sürerse sürsün tek adımdır.

Geri alınmayanlar: yalnızca odağı değiştiren tuşlar (Alt+H/J/K/L gibi) geçmişe yazılmaz, bu yüzden geri alma onların üstünden atlar. Pencerelerin açılıp kapanması da geri alınmaz. Geri döndüğün durumda o arada kapanmış bir pencere varsa düzenden çıkar; o arada açılmış bir pencere varsa düzene eklenir. Odak geri almadan sonra da aynı pencerede kalır.

Her çalışma alanının geçmişi ayrıdır: Alt+2'deyken Alt+Z yalnızca 2. çalışma alanındaki değişiklikleri geri alır.

Kontrol listesi:

1. Üç Konsole aç. Alt+Ctrl+H ile birini sola taşı, Alt+Z'ye bas; eski yerine dönmeli. Alt+Ctrl+Z ile yeniden taşınmalı.
2. Alt+T ile master'a geç, Alt+Z'ye bas; önceki layout'a dönmeli.
3. Alt'la fareyle bir pencereyi başka bir pencereyle yer değiştir, ya da sağ tıkla boyutlandır. Alt+Z tek basışta bütün sürüklemeyi geri almalı.
4. Birkaç değişiklik yap, aralarda Alt+H/L ile odağı gez. Alt+Z odak hareketlerini atlayıp yalnızca değişiklikleri geri almalı.
5. Bir değişiklik yap, sonra bir pencereyi kapat ve Alt+Z'ye bas; kapanan pencere geri gelmemeli, diğerleri eski düzene dönmeli.

### 2.6: Animasyonlar

Pencereler yerlerine niri'deki gibi süzülerek gidiyor ve her animasyon türü ayrı ayarlanabiliyor:

- Taşıma, boyut değiştirme, kaydırma ve layout geçişlerinde pencereler eski yerinden yenisine akar. Hareket sürerken yeni bir komut gelirse pencere durmadan yeni hedefe döner.
- Yeni pencere açılırken ve kapanırken animasyon var. Kapanan pencere son görüntüsüyle oynatılır.
- Çalışma alanı değiştirince ekran yana kayar (ya da ayara göre dikey kayar veya solarak geçer).
- Boyut değişirken program yeni boyuta yetişene kadar görüntüsü ölçeklenir.
- Fareyle sürüklerken pencereler animasyonsuz, doğrudan farenin altında kalır.

Ayarlar `~/.config/kwm/config.toml` içinde `[animations]` altında. Tamamı ve açıklamaları için: `crates/kwm-config/src/default.toml`.

```toml
[animations]
enabled = true     # false: hepsi kapalı, her şey anında
slowdown = 1.0     # hepsini bu kadar kat yavaşlatır; yakından bakmak için 10

# Her bölüm: off = true ile kapanır; hareket ya yaydır ya süre + eğri.
[animations.window_open]
style = "popin"    # fade, popin (büyüyerek belirir), slide (en yakın kenardan kayar)
scale = 0.9        # popin'de başlangıç boyutu
duration_ms = 150
curve = "ease-out-expo"   # linear, ease-out-quad, ease-out-cubic, ease-out-expo,
                          # ya da kendi eğrin: "cubic-bezier 0.05 0.9 0.1 1.05"

[animations.window_close]
style = "popin"
duration_ms = 150
curve = "ease-out-quad"

[animations.window_movement]
spring = { stiffness = 800, damping_ratio = 1.0 }   # damping_ratio < 1: yaylanır

[animations.window_resize]
spring = { stiffness = 800, damping_ratio = 1.0 }

[animations.workspace_switch]
style = "slide"    # slide, slide-vertical, fade
spring = { stiffness = 1000, damping_ratio = 1.0 }
```

Bir bölümde yalnızca değiştirmek istediğini yazman yeterli; yazmadıkların varsayılanda kalır. Aynı bölümde hem `spring` hem `duration_ms`/`curve` verilemez.

Kendi shader'ınla animasyon yazmak (niri'deki gibi) Aşama 6'da gelecek. Touchpad jestleri Aşama 3'te (gerçek donanım).

Kontrol listesi:

1. Birkaç Konsole aç ve kapat; açılırken büyüyerek belirmeli, kapanırken küçülerek solmalı.
2. Pencere taşı, genişlik ve layout değiştir; pencereler zıplamadan akmalı. Alt+1 / Alt+2 ile ekran yana kaymalı.
3. Ayar dosyana şunu ekle, kwm'i yeniden başlat ve dene:
   ```toml
   [animations.window_open]
   style = "slide"
   [animations.workspace_switch]
   style = "slide-vertical"
   [animations.window_movement]
   spring = { stiffness = 400, damping_ratio = 0.6 }
   ```
   Pencereler kenardan kayarak açılmalı, çalışma alanı dikey kaymalı, taşınan pencereler hedefi biraz geçip geri gelmeli (yaylanma).
4. `slowdown = 10` ile yavaş çekimde bak; takılan ya da yanlış yerden başlayan bir hareket görürsen söyle.

### 2.7: Ayarların kendiliğinden yüklenmesi ve ekranda hata

- `~/.config/kwm/config.toml` dosyasını kaydettiğin anda kwm yeni ayarları uygular; yeniden başlatmana ya da bir tuşa basmana gerek yok. Klavye düzeni ve tuş tekrar hızı da artık anında değişir.
- Ayar başarıyla yüklenince ekranın üstünde birkaç saniye yeşil bir "Config reloaded" şeridi çıkar.
- Dosyada bir hata varsa kwm çökmez, eski ayarlarla çalışmaya devam eder. Ekranın üstünde hatanın kendisini (hangi satır, ne bekleniyordu) gösteren kırmızı bir şerit çıkar ve sen düzeltene kadar kalır.
- kwm bozuk bir ayar dosyasıyla başlatılırsa da açılır: varsayılan ayarları kullanır ve hatayı gösterir.
- kwm'i başlatmadan bir ayar dosyasını kontrol etmek için: `~/Projects/kwm/scripts/run check-config` (başka bir dosya için sonuna yolunu yaz).

Kontrol listesi:

1. kwm açıkken ayar dosyanda örneğin `[layout]` altına `gap = 20` yaz ve kaydet. Yeşil şerit çıkmalı, pencerelerin arası hemen açılmalı.
2. Dosyaya bilerek bir hata yaz (örneğin `gap = "geniş"`) ve kaydet. Kırmızı şeritte hata satırıyla görünmeli, kwm çalışmaya devam etmeli, düzen değişmemeli.
3. Hatayı düzelt ve kaydet; kırmızı şerit yeşile dönüp kaybolmalı.
4. Dosyada hata varken kwm'i kapatıp yeniden başlat; varsayılan ayarlarla açılıp kırmızı şeridi göstermeli.
5. `scripts/run check-config` çalıştır; dosyan geçerliyse "is valid" yazmalı.

## Aşama 3: Gerçek donanım (tamamlandı; 3.3 harici ekran bekliyor)

Bu aşamada kwm Plasma'nın içinde pencere olarak değil, ekranı, klavyeyi ve fareyi doğrudan kendisi yöneterek çalışır. Bunun için Plasma'dan çıkmadan başka bir TTY'ye geçip orada giriş yapman gerekir. Plasma kapanmaz; arkada çalışmaya devam eder ve istediğin an ona dönebilirsin.

Önce yapılacaklar (Plasma'dayken):

- Açık işlerini kaydet. Bir şey ters giderse bilgisayarı yeniden başlatman gerekebilir.
- kwm'i Plasma'dayken bir kez derle ki TTY'de beklemeden açılsın: `cd ~/Projects/kwm && scripts/run --help`.
- Plasma'nın hangi TTY'de olduğunu öğren: bir terminalde `echo $XDG_VTNR` (genelde 1 ya da 2). Geri dönerken Ctrl+Alt ve bu numaradaki F tuşunu kullanacaksın.

### Önce bir kez: niri ile karşılaştırma

niri, kwm'in örnek aldığı ve aynı kütüphaneyle (Smithay) yazılmış bir compositor. Bu dizüstünde (Intel + NVIDIA) TTY'den sorunsuz açılıp açılmadığını görmek, ileride kwm'de çıkan bir sorunun kwm'den mi sürücüden mi geldiğini ayırt etmemizi sağlar.

1. Plasma'dayken indir: `nix build nixpkgs#niri --no-link`.
2. Ctrl+Alt+F3 ile TTY3'e geç ve kullanıcı adın ile şifrenle giriş yap.
3. `timeout 120 nix run nixpkgs#niri` yaz. niri açılır; 2 dakika sonra kendiliğinden kapanır (`timeout` bunun için, bir şey donarsa diye).
4. Bakılacaklar: dahili ekranda görüntü var mı, fare imleci hareket ediyor mu, harici ekran takılıysa onda da görüntü var mı. niri açılışta kısayol listesini gösterir; Super+Shift+E ve ardından Enter ile hemen çıkabilirsin.
5. Çıkınca TTY'nin yazı ekranına dönmelisin. `exit` yazıp Ctrl+Alt+F(Plasma'nın numarası) ile Plasma'ya dön.

niri ilk açılışta `~/.config/niri/config.kdl` adlı bir ayar dosyası oluşturur; denemeden sonra silebilirsin.

### 3.1: TTY'den tek ekran

- kwm bir TTY'den başlatılınca ekranı kendisi yönetir. Plasma'nın içindeyken pencere olarak, dışındayken ekranda açılır; bunu kendisi anlar.
- Değiştirici tuş burada **Super** (Meta), Alt değil. Ayar dosyandaki "Mod" kısayolları Super ile çalışır.
- Klavye düzeni: ayar dosyasında `[input.keyboard]` altında `layout` yazmıyorsa kwm sistemin klavye ayarını kullanır (`localectl status` ile görünen; sende tr,us ve Alt+Shift ile geçiş).
- Şimdilik yalnızca ana ekran kartına (Intel) bağlı ekranlar kullanılır. Dahili ekran ve Intel'e bağlı çıkışlar çalışır; NVIDIA'ya bağlı HDMI çıkışı 3.3'te gelecek.
- Fare imlecini artık kwm çiziyor (sistemin imleç teması).
- Ctrl+Alt+F1…F12 ile TTY'ler arasında geçilebilir. kwm'e geri dönünce ekran ve pencereler yerinde olmalı.
- Touchpad ayarları ayar dosyasında: `[input.touchpad]` altında `tap` (dokunarak tıklama), `natural_scroll` (ters kaydırma), `disable_while_typing`, `accel_speed`; fare için `[input.mouse]`. Kaydedince hemen uygulanır.
- kwm'in kaydı `~/.local/state/kwm/kwm.log` dosyasına yazılır (bir önceki çalıştırmanınki `kwm.log.old`). Bir sorun olursa bu dosyaya bakacağım.
- kwm çökerse ya da kapanırsa TTY'nin yazı ekranına dönülür. Ekran donarsa 5 dakika sonra `timeout` kwm'i kapatır.

Kontrol listesi:

1. Ctrl+Alt+F3 ile TTY3'e geç ve giriş yap.
2. `cd ~/Projects/kwm && timeout 300 scripts/run` yaz. kwm açılır; 5 dakika sonra kendiliğinden kapanır.
3. Ekran koyu gri olmalı, ortada fare imleci görünmeli. Fare ve touchpad imleci hareket ettirmeli, imleç ekranın dışına çıkmamalı.
4. Super+Enter ile Konsole aç. Klavye düzeni Plasma'daki gibi (Türkçe) olmalı; ğ, ş, ı yazılabilmeli.
5. Touchpad'e dokununca tıklama olmalı; iki parmakla kaydırınca Konsole'daki yazılar kaymalı.
6. Birkaç pencere daha aç; düzenler, çalışma alanları, animasyonlar ve fareyle taşıma Plasma içindeki gibi çalışmalı.
7. Ctrl+Alt+F(Plasma'nın numarası) ile Plasma'ya geç, sonra Ctrl+Alt+F3 ile geri dön. kwm'in ekranı geri gelmeli, pencereler yerinde olmalı, klavye ve fare çalışmalı.
8. kwm açıkken ayar dosyana `[input.touchpad]` altında `natural_scroll = true` yaz ve kaydet; kaydırma yönü hemen değişmeli. Sonra satırı sil.
9. Super+Shift+E ile çık. TTY'nin yazı ekranına dönmelisin. `exit` yazıp Plasma'ya dön.

Bir şey çalışmazsa Plasma'ya döndükten sonra `~/.local/state/kwm/kwm.log` dosyasına bakmamı söylemen yeterli.

### 3.2: Birden fazla ekran, ölçek ve yenileme hızı

- Çalışma alanları KDE'deki gibi bütün ekranlarda ortak: çalışma alanı 2'ye geçince bütün ekranlar birlikte 2'ye geçer. Her ekranın o çalışma alanında kendi pencereleri ve kendi layout'u vardır (bir ekranda scrolling, ötekinde master olabilir). Ekran başına ayrı çalışma alanları ileride seçenek olarak gelecek.
- Yeni pencereler odaktaki ekranda açılır. Odak ekranı bir penceresine tıklayınca, boş bir yerine tıklayınca ya da Mod+Ctrl+ok tuşlarıyla değişir. Mod+Ctrl+Shift+ok odaktaki pencereyi o yöndeki ekrana gönderir (pencere de odak da gider). Mod ile sürüklenen pencere başka ekranda bırakılırsa oraya taşınır.
- Bir ekran çıkarılınca pencereleri odaktaki ekrana geçer; ekran geri takılınca kendi pencereleri ona döner.
- Ekran ayarları ayar dosyasında, ekranın adıyla (`kwm msg outputs` ile görünür):

  ```toml
  [outputs."eDP-1"]
  scale = 1.25                  # 0.5 ile 4 arası, kesirli olabilir
  mode = "1920x1080@60"         # çözünürlük ve yenileme hızı; @ yoksa en yüksek hız
  position = { x = 0, y = 0 }   # yazılmazsa ekranlar soldan sağa dizilir
  transform = "normal"          # 90, 180, 270, flipped, flipped-90 ...
  off = false
  ```

  Hepsi kaydedince hemen uygulanır. Ekranın desteklemediği bir çözünürlük yazılırsa ekranın üstünde desteklenenler gösterilir.
- Kesirli ölçekte (1.25 gibi) uygulamalara ölçek doğrudan bildirilir; bunu destekleyen uygulamalar (Qt 6, GTK 4, Firefox) bulanık değil keskin görünür.

Harici ekran olmadığı için çoklu ekran şimdilik iki sanal ekranlı otomatik testle doğrulandı. Elle denenebilecekler:

1. TTY'de `timeout 300 scripts/run` ile kwm'i başlat ve Super+Enter ile Konsole aç.
2. Konsole'da `~/Projects/kwm/target/run/kwm msg outputs` yaz. Dahili ekran adıyla (büyük olasılıkla `eDP-1`), çözünürlüğü ve yenileme hızıyla görünmeli.
3. Ayar dosyana şunu ekle ve kaydet (ad 2. adımda gördüğün ad olmalı):

   ```toml
   [outputs."eDP-1"]
   scale = 1.25
   ```

   Her şey büyümeli; Konsole'daki yazılar bulanık değil keskin olmalı. 1.5 ve 1 ile de dene.
4. `mode = "1920x1080@60"` satırını ekle (ekranın 60 Hz'den yüksekse). `kwm msg outputs` 60 Hz göstermeli. Satırı silince eski hıza dönmeli.
5. İstersen `transform = "180"` yaz; ekran ters dönmeli, satırı silince düzelmeli.
6. Plasma'nın içinde de denenebilir: iç içe kwm'in ekranının adı `winit`. `[outputs."winit"]` altında `scale = 1.5` yazınca kwm penceresinin içi büyümeli.

### 3.4: Touchpad jestleri

(3.3, yani NVIDIA'ya bağlı HDMI çıkışı ve uykudan dönüş, harici ekran bulununca yapılacak. Jestler bu yüzden öne alındı.)

- **Üç parmakla yana kaydırma:** kaydırmalı (scrolling) düzende görünüm parmakları takip eder. Bırakınca en yakın sütuna oturur ve o sütun odaklanır. Hızlı kaydırırsan bir sonraki sütunlara kadar gider. Diğer düzenlerde üç parmak bir şey yapmaz.
- **Dört parmakla yana kaydırma:** çalışma alanı değiştirir (Plasma'daki gibi). Sola kaydırmak sonrakine, sağa kaydırmak öncekine geçer. Kayarken iki çalışma alanı yan yana görünür. Yarıdan fazla kaydırırsan ya da hızlı kaydırıp bırakırsan geçiş tamamlanır; yoksa geri döner.
- **İki parmak:** eskisi gibi programlara gider (sayfa kaydırma).

Kontrol listesi:

1. TTY'de `timeout 300 scripts/run` ile kwm'i başlat ve Super+Enter ile 3-4 Konsole aç; kaydırmalı düzende yan yana dizilmeliler.
2. Üç parmakla yavaşça sola kaydır. Pencereler parmağını takip etmeli; bırakınca bir sütun kenara oturmalı ve o pencere odaklanmalı.
3. Üç parmakla hızlıca kaydırıp bırak; birden fazla sütun ilerleyebilmeli.
4. Dört parmakla sola kaydır. Çalışma alanı 2 sağdan gelmeli; yarıdan fazla kaydırıp bırakınca 2'ye geçmeli.
5. Dört parmakla biraz sağa kaydırıp bırak. Yarıdan az olduğu için çalışma alanı 2'de kalmalı.
6. Dört parmakla sağa yeterince kaydır; çalışma alanı 1'e dönmeli.
7. Konsole'da iki parmakla kaydırma eskisi gibi yazıları kaydırmalı.

### 3.5: X11 programları (Steam)

- X11 programları (Steam, eski programlar, bazı oyunlar) xwayland-satellite üzerinden açılır. kwm, X11 bağlantı noktasını (`DISPLAY`, örneğin `:1`) kendisi açar. Bir X11 programı bağlandığı anda xwayland-satellite'ı başlatır; X11 programı yokken hiçbir şey çalışmaz. xwayland-satellite kapanırsa bir sonraki X11 programında yeniden başlar.
- xwayland-satellite kwm'in Nix paketiyle ve `scripts/run` ile birlikte gelir; ayrıca kurmana gerek yok.
- X11 pencereleri Wayland pencereleri gibi düzene yerleşir. Taşıma, odak ve çalışma alanları aynı çalışır.
- Kapatmak istersen ayar dosyasında `[xwayland]` altına `off = true` yaz (yalnızca kwm başlarken okunur).

Kontrol listesi:

1. TTY'de `timeout 600 scripts/run` ile kwm'i başlat (Steam'in açılması uzun sürebileceği için 10 dakika).
2. Super+Enter ile Konsole aç ve `echo $DISPLAY` yaz. `:0` ya da `:1` gibi bir şey yazmalı.
3. Konsole'da `steam` yaz. Steam'in penceresi birkaç saniye içinde açılıp düzene yerleşmeli. Giriş yapabilmeli ve kütüphaneni görebilmelisin.
4. Steam'in menülerine tıkla; açılır menüler doğru yerde çıkmalı.
5. İstersen küçük bir oyun aç; ses ve görüntü gelmeli. (Oyun performansı ve tam ekran ayrıntıları Aşama 7'de.)
6. Steam'den çık. Bir sonraki X11 programı yine açılabilmeli.

### Kaydırmalı düzen niri ile karşılaştırıldı (2026-12-04)

niri'nin kaydırmalı düzen kodu satır satır incelendi; farklar düzeltildi, eksik komutlar eklendi:

- **Görünüm:** Odaktaki sütun tamamen görünüyorsa görünüm hiç kaymaz; görünmüyorsa hangi kenara hizalamak daha az kaydırma gerektiriyorsa oraya kayar.
- **Ortalama seçenekleri** (`[layout]` altında): `center_focused_column` ile odaktaki sütun hiç (`never`), her zaman (`always`) ya da önceki sütunla birlikte sığmadığında (`on-overflow`) ortalanır. `always_center_single_column = true` ile tek kalan sütun ortalanır.
- **Pencere kapanınca:** Sağdaki sütun yerine kayar ve odaklanır. Az önce açıp kapattığın bir pencerede odak ve görünüm açmadan önceki hale döner. Soldaki bir sütun kapanınca odaktaki sütun ekranda yerinden oynamaz. Sağda boşluk kalmaz.
- **Üç parmakla kaydırma:** Bırakınca görünüm, kaydırmanın hızıyla varacağı yere en yakın oturma noktasına oturur: bir sütunun sol kenarı, sağ kenarı ya da ortası. Kaydırma yönündeki tamamen görünen en uzak sütun odaklanır. Bir ekran genişliği için 1200 birim parmak hareketi gerekir. Bırakmadan önce durursan hız sıfırlanır.
- **Yeni kısayollar:**

| Tuş | Ne yapar |
|---|---|
| Mod+Shift+Eksi / Mod+Shift+Eşittir | Sütundaki odaktaki pencereyi kısaltır / uzatır |
| Mod+Ctrl+R | Sütundaki pencerelerin yüksekliğini eşitler |
| Mod+Ctrl+F | Odaktaki sütunu ekrandaki boş alana genişletir |
| Mod+Ctrl+C | Ekranda görünen sütunları ortalar |
| Mod+Shift+Home / Mod+Shift+End | Odaktaki sütunu en başa / en sona taşır |

  Fareyle de Mod + sağ tık ile bir pencerenin üst ya da alt kenarından tutup sütun içindeki yüksekliğini değiştirebilirsin.

Kontrol listesi:

1. 4 Konsole aç (yarım genişlik). En sağdakini kapat: üçüncü pencere sağa yaslanmalı ve odaklanmalı, sağda boşluk kalmamalı.
2. Yeni bir Konsole aç ve hemen kapat: odak ve görünüm önceki hale dönmeli.
3. Ortadaki bir pencereye geçip kapat: sağındaki pencere yerine kaymalı ve odaklanmalı.
4. Üç parmakla yavaş ve hızlı kaydır: bırakınca bir sütun kenarına ya da ortasına oturmalı, sıçrama olmamalı.
5. Mod+[ ile iki pencereyi aynı sütuna al. Mod+Shift+Eşittir ve Mod+Shift+Eksi ile yükseklikler değişmeli, Mod+Ctrl+R eşitlemeli. Mod + sağ tıkla iki pencerenin arasındaki kenarı sürükleyebilmelisin.
6. Bir pencereyi Mod+Eksi ile daralt, sonra Mod+Ctrl+F ile genişlet: boş alanı doldurmalı.
7. Mod+Ctrl+C: görünen sütunlar ortalanmalı.
8. Mod+Shift+Home ve Mod+Shift+End: odaktaki sütun en başa ve en sona gitmeli.

## Aşama 4: Plasma shell (devam ediyor)

### 4.1: Panel ve masaüstü

- kwm artık plasmashell'in istediği temel protokolleri sunuyor: paneller ve masaüstü için layer-shell, ekran sırası (`kde_output_order_v1`; bu olmadan plasmashell hiçbir şey çizmiyor), birincil ekran, Plasma'nın yüzey rolleri (`org_kde_plasma_shell`) ve pencere etkinleştirme (`xdg-activation`).
- Masaüstü pencerelerin altında, paneller üstünde çizilir. Ekranın bir kenarındaki paneller, Plasma'da "pencereler üstünü kaplayabilir" ayarında olsalar bile pencerelere ayrılan alandan düşülür; pencereler panelin altına girmez. Bunu istemezsen ayar dosyasında `[layout]` altına `avoid_panels = false` yaz.
- Takvim, sistem tepsisi ve uygulama başlatıcı gibi açılır pencereler (applet popup), bildirimler ve ekran üstü göstergeler düzene girmez: Plasma'nın istediği yerde, pencerelerin üstünde açılır.
- Bir panele tıklayınca klavye ona geçer (örneğin başlatıcıda arama). Masaüstüne ya da bir pencereye tıklayınca açık popup kapanır.
- Henüz yok: görev çubuğunda pencerelerin görünmesi (4.2), sanal masaüstleri ve Pager (4.3), Plasma kısayolları (4.4), otomatik gizlenen paneller ve SDDM oturumu (4.5).

Plasma'nın içinde iç içe denemek için (gerçek masaüstün etkilenmez, ayarlarının kopyası kullanılır):

```sh
cd ~/Projects/kwm
scripts/plasma-nested
```

Kontrol listesi:

1. kwm penceresinde duvar kağıdın ve panelin görünmeli.
2. Saate tıkla: takvim panelin üstünde açılmalı. Masaüstüne tıklayınca kapanmalı.
3. Uygulama başlatıcıya tıkla, bir şey yaz: arama çalışmalı; listeden Konsole'u aç. Konsole düzene yerleşmeli.
4. Sistem tepsisindeki ses ya da ağ simgesine tıkla: açılır pencere doğru yerde çıkmalı.
5. kwm penceresini kapatınca hepsi kapanmalı.

### 4.2: Görev çubuğu

- Açık pencereler Plasma'nın görev çubuğunda görünür: simgesi, başlığı ve hangisinin etkin olduğu. Başlık değişince (örneğin Dolphin'de klasör değiştirince) görev çubuğu da güncellenir.
- Görev çubuğunda bir pencereye tıklayınca o pencere etkinleşir; başka bir çalışma alanındaysa oraya geçilir. Sağ tık menüsündeki "Kapat" pencereyi kapatır.
- Henüz yok: küçültme (döşeme düzeninde küçültülmüş pencerenin yeri yok; ileride düşünülecek), pencerelerin sanal masaüstüne göre süzülmesi (4.3).

Kontrol listesi (Plasma'dayken `scripts/plasma-nested`; kwm Plasma'nın içinde pencere olarak açılır):

1. Konsole ve Dolphin aç. İkisi de görev çubuğunda görünmeli; son açılan vurgulu olmalı.
2. Görev çubuğunda diğerine tıkla: o pencere odaklanmalı ve vurgusu geçmeli.
3. Dolphin'de başka bir klasöre geç: görev çubuğundaki başlık (üstüne gelince) değişmeli.
4. Görev çubuğunda bir pencereye sağ tıklayıp "Kapat"ı seç: pencere kapanmalı ve görev çubuğundan kalkmalı.

### 4.3: Sanal masaüstleri ve Pager

- kwm'in çalışma alanları Plasma'ya sanal masaüstleri olarak görünür ("Desktop 1", "Desktop 2" ...). Pager hangi masaüstünde olduğunu ve her masaüstündeki pencereleri gösterir.
- Pager'da bir masaüstüne tıklayınca kwm o çalışma alanına geçer (animasyonla). Mod+2 gibi kwm kısayollarıyla geçince Pager da güncellenir.
- Pager'ın sağ tık menüsünden masaüstü eklenebilir ve silinebilir; silinen masaüstünün pencereleri bir öncekine geçer. (Ayar dosyası yeniden yüklenince sayı yine `[workspaces] count` olur.)
- Görev çubuğu her pencerenin hangi masaüstünde olduğunu bilir: "yalnızca bu masaüstünün pencerelerini göster" ayarı çalışır, pencerenin sağ tık menüsünden başka masaüstüne taşınabilir.
- Henüz yok: masaüstü adlarını değiştirmek ve Sistem Ayarları'ndaki sanal masaüstü sayfası (KWin'in DBus arayüzü, ileride).

Kontrol listesi (Plasma'dayken `scripts/plasma-nested`; kwm Plasma'nın içinde pencere olarak açılır):

1. Panelinde Pager yoksa: kwm penceresindeki panele sağ tıkla, "Pencere Öğeleri Ekle" (Add Widgets) ile "Pager"ı ekle. Bu yalnızca denemedeki kopyayı değiştirir, gerçek panelin aynı kalır.
2. Pager 4 masaüstü göstermeli, 1'i etkin olmalı.
3. Bir Konsole aç: Pager'da 1. masaüstünde küçük bir pencere çerçevesi görünmeli.
4. Pager'da 3'e tıkla: kwm 3. çalışma alanına geçmeli, Pager'da 3 etkin olmalı.
5. Alt+1 ile geri dön: Pager 1'i göstermeli.
6. Görev çubuğunda Konsole'a sağ tıklayıp başka bir masaüstüne taşı: Konsole o çalışma alanına gitmeli.

### 4.4: Plasma'nın kısayolları

- kwm, KWin'in içinde çalışan kısayol servisini (`org.kde.kglobalaccel`) kendisi sunuyor. Uygulamalar ve Plasma kısayollarını buraya kaydediyor; kwm tuşları eşleyip ilgili uygulamaya haber veriyor. Kısayollar `~/.config/kglobalshortcutsrc` dosyasından okunuyor, yani Plasma'da ayarladıkların geçerli.
- Örnekler: yalnızca Meta ya da Alt+F1 başlatıcıyı açar; ses ve parlaklık tuşları; Konsole için Ctrl+Alt+T gibi `.desktop` kısayolları programı başlatır.
- kwm'in kendi kısayolları önce gelir; Plasma'nın kısayolları yalnızca kwm'de karşılığı olmayan tuşlarda çalışır. kwm'in bir kısayolu kullanıldıktan sonra Meta'yı bırakmak başlatıcıyı açmaz.
- KWin'in DBus arayüzünün ilk parçası da eklendi (`org.kde.KWin.activeOutputName`): Plasma başlatıcıyı hangi ekranda açacağını buradan soruyor.
- Plasma (ya da KWin) zaten çalışırken bu servisler kwm'e geçmez; kwm onları yalnızca boşsa alır. Plasma'nın içinden pencere olarak çalışan normal kwm'de (scripts/run) bu yüzden kapalıdır; `scripts/plasma-nested` ise kendi DBus oturumunda çalıştığı için açıktır.
- kwm Plasma'nın içinde pencere olarak çalışırken dıştaki KWin'den, pencere odaktayken kendi kısayollarını devre dışı bırakmasını istiyor (sanal makine programlarının kullandığı zwp_keyboard_shortcuts_inhibit). Böylece Alt+F1 ve Meta iç içe oturuma gidiyor; pencereden çıkınca dıştaki kısayollar geri gelir.
- Henüz yok: Sistem Ayarları'nın Kısayollar sayfasında yapılan değişikliklerin dosyaya kaydedilmesi (oturum boyunca geçerli olur), kısayol bağlamları, KWin'in kendi kısayolları (masaüstüne geç, pencere kapat gibi; kwm'in kendi kısayolları onların yerini tutuyor).

Kontrol listesi (Plasma ekrandayken `scripts/plasma-nested`; kwm Plasma'nın içinde pencere olarak açılır, panel gelene kadar bekle):

1. kwm penceresine tıkla ve Alt+F1'e bas: iç içe Plasma'nın başlatıcısı açılmalı (dıştaki değil). Tekrar basınca kapanmalı. Yalnızca Meta'ya basıp bırakmak da aynısını yapmalı.
2. Başlatıcı açıkken bir şey yaz: arama çalışmalı.
3. kwm penceresinin dışına (dıştaki Plasma'ya) tıkla ve Alt+F1'e bas: bu sefer dıştaki başlatıcı açılmalı.

Not: kwm penceresi ekranda değilken (başka bir TTY'ye geçince ya da ekran kilitliyken) iç içe kwm çizim yapmaz; o sırada açılan plasmashell paneli getirmeden bekler. Denemeyi Plasma ekrandayken yap.

### 4.5: "Plasma (kwm)" oturumu

- Giriş ekranında (SDDM) "Plasma (kwm)" adında yeni bir oturum var. Bu, tam Plasma oturumu; tek fark, KWin'in yerine kwm çalışması. Panel, bildirimler, ayarlar ve arka plan servisleri, normal Plasma'daki gibi Plasma'nın kendi systemd servisleriyle başlıyor.
- Nasıl çalışıyor: Plasma, KWin'i `plasma-kwin_wayland.service` adlı systemd servisiyle başlatır. `startplasma-kwm` yalnızca bu oturum için bu servisin yerine kwm'i koyar. Bu ayar `$XDG_RUNTIME_DIR` altında geçici bir dosyadır; oturum bitince silinir. Normal "Plasma (Wayland)" oturumu değişmez.
- kwm, KWin'in yaptığı gibi ekranın adını (`WAYLAND_DISPLAY`) ve X11 ekranını oturumun geri kalanına bildirir, sonra `org.kde.KWinWrapper` adını alarak "hazırım" der. kwm kapanırsa oturum da biter ve giriş ekranı geri gelir.
- Çıkış yaparken Plasma, kwm'den bütün pencereleri kapatmasını ister (`org.kde.KWin.Session`). Kapanmayan bir pencere varsa 10 saniye sonra bir bildirim çıkar: "Çıkışı iptal et" ya da "Yine de çık". Seçim yapılmazsa 2 dakika sonra çıkılır. Bu davranış KWin'deki gibidir.
- kwm, systemd'nin durdurma sinyalinde (SIGTERM) düzgün kapanır.
- Güvenlik önlemleri: aynı kullanıcı için başka bir Plasma oturumu açıksa `startplasma-kwm` başlamaz. kwm 30 saniye içinde açılmazsa oturumu bitirir, böylece siyah ekranda kalmazsın.
- Henüz yok:
  - Ekran kilidi. KWin'in içinde çalışıyor. Meta+L ve boşta kalınca kilitlenme çalışmaz; kapağı kapatınca uyku olur ama kilit olmaz.
  - Otomatik gizlenen paneller (4.6).
  - Ekran ayarları sayfası (kscreen). Ekranlar `~/.config/kwm/config.toml` içindeki `[outputs]` ile ayarlanır.

Kontrol listesi (gerçek oturum: önce normal Plasma'dan çık, giriş ekranında oturum seçiminden "Plasma (kwm)"i seç):

1. Giriş yap: Plasma'nın açılış ekranı, sonra panel ve duvar kâğıdı gelmeli. Pencereler kwm'in düzeniyle döşenmeli.
2. Yalnızca Meta'ya basıp bırak: başlatıcı açılmalı. Alt+F1 de aynısını yapmalı.
3. Ses ve parlaklık tuşları çalışmalı, ekranda OSD görünmeli.
4. Ctrl+Alt+T gibi Plasma'da tanımlı bir kısayol programı açmalı.
5. Görev çubuğu, Pager, bildirimler ve sistem tepsisi çalışmalı. Wi-Fi, ses ve pil simgeleri açılmalı.
6. Kate'te kaydedilmemiş bir belge bırak ve başlatıcıdan "Oturumu Kapat"ı seç. Kate "kaydet?" diye sormalı; 10 saniye sonra kwm'in bildirimi çıkmalı. "Çıkışı iptal et"e basınca oturum açık kalmalı.
7. Kate'i kapatıp yeniden "Oturumu Kapat": giriş ekranı gelmeli.
8. Sonra "Plasma (Wayland)" ile giriş yap: normal Plasma, KWin'le eskisi gibi açılmalı.

Bir şey ters giderse: kwm'in kaydı `~/.local/state/kwm/kwm.log`, oturumun kaydı `journalctl --user -b`. Ctrl+Alt+F3 ile TTY3'e geçip `loginctl terminate-user $USER` komutu oturumu kapatır.

## Bir sorun görünce

kwm'i ayrıntılı kayıtla başlatırsan, sorun olduğunda hangi tuşların geldiği ve hangi kısayolun çalıştığı bir dosyaya yazılır:

```sh
RUST_LOG=kwm=debug scripts/run 2>&1 | tee /tmp/kwm.log
```

Sorunu yaşadıktan sonra kwm'i kapatıp Claude'a `/tmp/kwm.log` dosyasına bakmasını söylemen yeterli.
