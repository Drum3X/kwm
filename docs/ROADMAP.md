# kwm: yol haritası

`kwm` geçici bir ad. KDE Plasma'da KWin'in yerine geçen, Rust ve Smithay ile yazılmış bir Wayland compositor. Birden fazla tiling düzenini destekliyor: niri tarzı yatay kaydırma, oz tarzı dikey şerit, master-stack, dwindle ve monocle.

Kodu yapay zeka ajanları yazıyor. Kullanıcı koda dokunmuyor; kararları veriyor, her aşamanın sonunda sonucu deneyip onaylıyor. Plan buna göre kuruldu: her aşamanın otomatik testleri ve kullanıcının kendi elleriyle kontrol edebileceği bir kabul listesi var.

## 1. Verilen kararlar (2026-12-03)

| Konu | Karar |
|---|---|
| Temel | Rust + Smithay, sıfırdan. niri ve oz-wm yalnızca referans olarak okunuyor, fork'lanmıyor. |
| Plasma kapsamı | Aşamalı: önce plasmashell ve global kısayollar, sonra Sistem Ayarları modülleri, en son ekran kilidi ve efektler. |
| Yapılandırma | Asıl kaynak bir config dosyası (hot reload). Sistem Ayarları'nda bir KCM sayfası aynı dosyayı düzenliyor. |
| Layout seçimi | Her workspace'in kendi layout'u var ve kısayolla anında değişebiliyor. |
| Workspace modeli | KDE sanal masaüstleri. Pager, Overview ve KCM doğrudan çalışıyor. |
| X11 | Önce xwayland-satellite, sonra Smithay'in X11Wm'i ile dahili Xwayland. |
| Proje türü | Kişisel ama açık kaynak (GPL-3.0). Öncelik geliştiricinin kendi makinesi. |
| Animasyon | Baştan zorunlu (yay fiziği). Blur ve Overview gibi efektler sonraki aşamalarda. |

## 2. Hedef donanım

Geliştirme ve test makinesi `nitro`:

- Intel Raptor Lake iGPU (UHD) ve NVIDIA RTX 4050 Mobile. Varsayılan render iGPU'da yapılıyor.
- Dahili ekran (eDP-1), DP ve HDMI-A-1 Intel kartında (`card1`). HDMI-A-2 ise NVIDIA kartında (`card0`).
- NixOS (unstable), Plasma 6 ve Secure Boot açık.

Buradan çıkan zorunluluk şu: harici ekranı NVIDIA çıkışına takınca görüntünün iGPU'da render edilip NVIDIA'ya kopyalanması gerekiyor (multi-GPU). Bu yüzden bu destek "olsa iyi olur" değil, gerçek donanım aşamasının parçası.

## 3. Mimari

Cargo workspace olarak kuruluyor:

```
kwm/
  crates/
    kwm-layout/      Saf düzen motoru. Wayland'den bağımsız, yalnızca dikdörtgen hesaplıyor; testlerin çoğu burada.
    kwm-anim/        Yay fiziği ve geçişler (düzenin hedef konumundan ekrandaki konuma).
    kwm-config/      Config dosyası, şeması ve hot reload.
    kwm-compositor/  Smithay tarafı: backend (winit/udev), render, girdi, xdg-shell, layer-shell, Xwayland.
    kwm-kde/         KDE Wayland protokolleri ve KWin'in DBus arayüzlerinin karşılıkları.
    kwm-ipc/         `kwm msg ...` komut satırı ve soket (betikler, Kioku/ajan testleri için).
  kcm/               Sistem Ayarları sayfası (C++/QML, KDE Frameworks 6).
  session/           Plasma oturum dosyaları (systemd unit'leri, wayland-sessions girdisi).
  nix/               Flake: paket, NixOS modülü, geliştirme ortamı.
  tests/             Entegrasyon testleri: compositor'ı headless çalıştırıp gerçek istemcilerle deneyen testler.
```

### 3.1 Layout motoru

Her workspace iki şey tutuyor:

1. **Ortak pencere listesi:** pencerelerin sırası ve odak geçmişi. Bu liste layout'tan bağımsız.
2. **Etkin layout ve onun kendi durumu:** sütun genişlikleri, satırlar, master oranı, dwindle ağacı gibi.

Her layout aynı arayüzü (trait) uyguluyor. Bu arayüz şu olaylara cevap veriyor: pencere ekle, pencere kaldır, odak yönü, taşıma, boyut değiştirme ve layout'a özel komutlar. Çıktısı her pencere için bir hedef dikdörtgen ve görünüm kaydırma konumu.

Layout değiştirmek ortak listeden yeni layout'un durumunu kurmak demek. Sıra ve odak korunuyor. Eski layout'un durumu workspace'te saklanıyor, aynı layout'a dönünce genişlikler ve satırlar geri geliyor.

Kayan (floating) pencereler her workspace'te layout'un üstünde ayrı bir katmanda duruyor. Her layout'ta aynı şekilde çalışıyorlar.

İlk sürümdeki layout'lar:

| Layout | Davranış | Referans |
|---|---|---|
| `scrolling` | Sonsuz yatay şerit. Her sütunda bir ya da daha fazla pencere üst üste duruyor. Genişlik hazır oranlar arasında geçiyor. | niri |
| `strip` | Sonsuz dikey şerit. Her satırda bir ya da yan yana birkaç pencere var. Satır birleştirme (`join`, `slurp`), yükseklik ön ayarları ve kenara yapışma destekleniyor. | oz-wm |
| `master` | Bir ya da daha fazla ana pencere ve yanında yığın. Ana alanın konumu (sol, sağ, üst, orta), oranı ve ana pencere sayısı değiştirilebiliyor. | dwm, Hyprland master |
| `dwindle` | İkili ağaç. Her yeni pencere odaktaki alanı ikiye bölüyor; bölme yönü en-boy oranına göre seçiliyor ya da elle zorlanabiliyor. | bspwm, Hyprland dwindle |
| `monocle` | Tek pencere tam alan; diğerleri arasında geçiş yapılıyor. | dwm |

Ortak özellikler: iç ve dış boşluklar (gap), odak takip eden kaydırma, pencere kuralları (uygulama kimliği ve başlığa göre layout, workspace, kayan pencere, boyut) ve her workspace için en az 20 adımlık geri alma.

### 3.2 Animasyon

Layout yalnızca hedefi söylüyor. `kwm-anim` her pencerenin ekrandaki konumunu yay fiziğiyle bu hedefe götürüyor. Yeni bir hedef gelince animasyon kesilmeden yeni hedefe yöneliyor.

Kaydırma, taşıma, boyut değiştirme, layout geçişi, workspace geçişi, pencere açılıp kapanması ve touchpad jestleri animasyonlu. Boyut değişirken istemci yeni boyuta geç cevap verirse eski görüntü ölçeklenip kırpılarak gösteriliyor (niri'nin yöntemi).

### 3.3 Plasma ile bağlantı

Plasma bileşenleri KWin'le iki yoldan konuşuyor: Wayland protokolleri ve DBus. `kwm-kde` ikisini de sağlıyor. Protokol tanımları `plasma-wayland-protocols` paketinden alınıyor, davranış KWin'in kaynak kodundan okunarak birebir uygulanıyor.

| Plasma bileşeni | KWin'den beklediği | Aşama |
|---|---|---|
| Oturum başlatma | `plasma-kwin_wayland.service` drop-in'i, `org.kde.KWinWrapper` DBus adı | 4 |
| plasmashell (panel, masaüstü, OSD, bildirimler) | layer-shell, **`kde_output_order_v1` (bu olmadan hiçbir şey çizilmiyor)**, `org_kde_plasma_shell`, `kde_screen_edge_v1`, `kde_primary_output_v1`, `xdg-activation` | 4 |
| Görev çubuğu | `org_kde_plasma_window_management` | 4 |
| Pager ve sanal masaüstleri | `org_kde_plasma_virtual_desktop_management` ve `org.kde.KWin.VirtualDesktopManager` DBus | 4 |
| Global kısayollar | `org.kde.KGlobalAccel` DBus arayüzü; kwm'in içinde Rust ile yeniden yazılıyor (Plasma 6.8'de kglobalacceld yalnızca bir kütüphane) | 4 |
| Oturum kapatma ve kaydetme (ksmserver) | `org.kde.KWin.Session` DBus | 4 |
| Klavye düzeni widget'ı | `org.kde.KeyboardLayouts` DBus | 4 |
| Pencere dekorasyonları | `org_kde_kwin_server_decoration` ve `xdg-decoration` (tiling'de çerçeve ve odak kenarı) | 4 |
| KRunner, Spectacle, KDE Connect | `org.kde.KWin.ScreenShot2` ve `org.kde.KWin.WindowsRunner` DBus, `xdg-activation` | 5 |
| Ekran ayarları (KScreen) | `kde_output_device_v2` ve `kde_output_management_v2` | 5 |
| Girdi ayarları (fare, touchpad, klavye) | `org.kde.KWin.InputDevice` DBus | 5 |
| Gece ışığı | `org.kde.KWin.NightLight` DBus ve gamma kontrolü | 5 |
| Ekran paylaşımı, kayıt ve görev çubuğundaki pencere önizlemeleri (portal-kde, libtaskmanager) | `zkde_screencast_unstable_v1` ve PipeWire | 5 |
| Güç yönetimi (PowerDevil) | idle bildirimi ve `org_kde_kwin_dpms` | 6 |
| Ekran kilidi | KScreenLocker kütüphanesini saran C++ yardımcı (`kwm-locker`) ve ayrıcalıklı Wayland bağlantısı; yedek olarak `ext-session-lock-v1` | 6 |
| Blur, kontrast, gölge, slide | `org_kde_kwin_blur` ve benzerleri | 6 |
| Genel Bakış ve masaüstü ızgarası | KWin effect'lerinin karşılıkları | 7 |

Tablo Aşama 0 araştırmasıyla güncellendi; ayrıntılar ve kaynaklar [docs/research/](research/README.md) altında.

KDE protokollerinin Rust bağları `wayland-protocols-plasma` crate'inden değil, nixpkgs'teki `plasma-wayland-protocols` XML'lerinden `wayland-scanner` ile üretiliyor. Crate'teki protokoller eski sürümlerde kalmış (örneğin pencere yönetimi 18, Plasma 6.8'de 23).

### 3.4 Oturum

Plasma 6'da `startplasma-wayland`, KWin'i `plasma-kwin_wayland.service` adlı bir systemd kullanıcı servisiyle başlatıyor. kwm iki yoldan biriyle bağlanacak:

- **Ayrı oturum (önerilen):** SDDM'de "Plasma (kwm)" adlı bir giriş. KWin servisinin yerine kwm servisi geçiyor. Normal Plasma oturumu hiç değişmeden kalıyor, bir şey bozulursa çıkış yapıp normal oturuma girmek yetiyor.
- **Geliştirme modu:** mevcut Plasma oturumunun içinde bir pencere olarak (winit backend) iç içe çalışma.

## 4. Test ve doğrulama

Kodu ajanlar yazdığı için hiçbir değişiklik "derleniyor" diye kabul edilmiyor. Her değişikliğin bir kanıtı olmalı.

- **Layout testleri:** her layout için birim testleri ve rastgele işlem dizileriyle özellik testleri (property test). Örnek özellikler: pencereler çakışmıyor, hepsi workspace alanının içinde, layout değişince sıra ve odak korunuyor.
- **Görüntü testleri:** belirli senaryoların layout çıktısının kayıtlı sonuçla karşılaştırılması (golden test). Değişiklik varsa SVG olarak görselleştirilip kullanıcıya gösteriliyor.
- **Entegrasyon testleri:** compositor headless çalıştırılıyor, gerçek Wayland istemcileri (`foot`, Qt ve GTK test uygulamaları) açılıyor, `kwm msg` ile komut gönderilip durum kontrol ediliyor ve ekran görüntüleri karşılaştırılıyor.
- **Plasma testleri:** Aşama 4'ten itibaren plasmashell iç içe oturumda başlatılıyor ve `WAYLAND_DEBUG` çıktısında eksik protokol kalmadığı kontrol ediliyor.
- **CI:** GitHub Actions üzerinde Nix ile derleme, `clippy` ve tüm testler.
- **Kullanıcı kontrolü:** her aşamanın sonunda kullanıcının deneyeceği kısa bir liste. Kullanıcı onay vermeden bir sonraki aşamaya geçilmiyor.

## 5. Aşamalar

Süreler takvim tahmini değil. Her aşama ancak kabul listesi tamamlanınca bitmiş sayılıyor.

### Aşama 0: Hazırlık ve araştırma (2026-12-03 tamamlandı ve onaylandı)

Sonuçlar: [docs/research/](research/README.md). plasmashell'i iç içe bir compositor'da yalıtılmış olarak çalıştıran test betiği: `scripts/plasmashell-nested.sh`.

- Repo, Cargo workspace, Nix flake (geliştirme ortamı, paket), CI ve lisans.
- Araştırma:
  1. plasmashell'i layer-shell destekleyen başka bir compositor'da (niri ya da Smithay'in örnek compositor'ı Anvil) iç içe çalıştırıp `WAYLAND_DEBUG` ile hangi protokolleri istediğini ve nerede durduğunu kaydetmek.
  2. KWin kaynağında Plasma bileşenlerinin çağırdığı DBus arayüzlerini listelemek.
  3. kglobalaccel'in Plasma 6'da KWin dışında, bağımsız bir daemon olarak çalışıp çalışamayacağını öğrenmek.
  4. kscreenlocker'ın KWin'e nasıl bağlandığını ve `ext-session-lock-v1` ile değiştirilip değiştirilemeyeceğini öğrenmek.
  5. Smithay'in multi-GPU desteğinin Intel ve NVIDIA ikilisinde, özellikle NVIDIA'ya bağlı HDMI çıkışında nasıl çalıştığını öğrenmek.
- Bulgular `docs/research/` altına yazılıyor. Bu belgedeki tablolar bulgulara göre güncelleniyor.

**Kabul:** `nix develop` ve `cargo test` çalışıyor. Araştırma belgeleri yazılmış ve plan güncellenmiş.

### Aşama 1: İç içe çalışan temel compositor (2026-12-04 kullanıcı denemesiyle onaylandı)

Deneme adımları: [docs/DENEME.md](DENEME.md). Ek olarak yapılanlar: ekransız (headless, pixman) backend, `kwm msg screenshot`, gerçek istemcilerle uçtan uca test (`crates/kwm-compositor/tests/headless.rs`), Türkçe klavyede kısayolların tuş konumuna göre de eşleşmesi.

- winit backend: Plasma'nın içinde bir pencere olarak açılıyor.
- xdg-shell, klavye ve fare odağı, istemci başlatma.
- İlk layout olarak `scrolling`. Sabit kısayollar: odak, taşıma, genişlik, pencere kapatma, terminal açma.
- `kwm msg` IPC ve basit bir config dosyası.

**Kabul:** iç içe kwm'de `foot`, Kate ve Dolphin açılıyor, kaydırmalı düzende geziniliyor.

### Aşama 2: Layout motoru ve animasyon (2026-12-04 kullanıcı denemesiyle onaylandı; 2.6'nın elle denemesi sürüm öncesi testlere bırakıldı)

Parçalar: 2.1 layout değiştirme, master ve monocle (2026-12-04 tamamlandı ve onaylandı); 2.2 dwindle ve strip (2026-12-04 tamamlandı ve onaylandı); 2.3 çalışma alanları (2026-12-04 tamamlandı ve onaylandı; iç içe denemede kendi workspace'leri, Aşama 4'te KDE sanal masaüstlerine bağlanacak); 2.4 kayan pencereler, pencere kuralları ve döşenmiş pencereleri fareyle taşıma ve boyutlandırma (2026-12-04 tamamlandı ve onaylandı); 2.5 geri alma (2026-12-04 tamamlandı ve onaylandı; her çalışma alanı için 50 adım); 2.6 animasyon (2026-12-04 tamamlandı; açılış, kapanış, taşıma, boyut ve çalışma alanı animasyonları ayrı ayrı ayarlanabiliyor: yay ya da süre ve eğri, cubic-bezier, stiller; touchpad jestleri Aşama 3'te, kendi shader'ları Aşama 6'da); 2.7 config hot reload ve ekranda hata gösterme (2026-12-04 tamamlandı ve onaylandı; dosya saniyede iki kez kontrol ediliyor, hata kırmızı şeritte, bozuk ayarla açılışta varsayılanlar, kwm check-config).

- Beş layout'un hepsi, workspace başına layout seçimi ve geçişler.
- Kayan pencere katmanı, pencere kuralları, gap'ler ve geri alma.
- `kwm-anim` ile tüm geçişlerin animasyonu.
- Config'in hot reload'u ve config hatalarının ekranda gösterilmesi (compositor çökmüyor).

**Kabul:** iç içe kwm'de her layout deneniyor, layout'lar arasında geçince pencere sırası korunuyor, animasyonlar akıcı.

### Aşama 3: Gerçek donanım (2026-12-04 tamamlandı ve onaylandı; 3.3 NVIDIA HDMI ve uykudan dönüş harici ekran bulununca, niri ile karşılaştırılan kaydırmalı düzenin elle denemesi sürüm öncesi testlerde)

Parçalar: 3.1 TTY'den tek ekran: udev/DRM, libseat, libinput, kwm'in çizdiği imleç, TTY geçişi, touchpad ve fare ayarları, dosyaya kayıt, sistemin klavye düzeni (2026-12-04 tamamlandı ve onaylandı); 3.2 birden fazla ekran, ölçek ve yenileme hızı (2026-12-04 tamamlandı ve onaylandı; imleç niri'den uyarlandı, cursor-shape protokolü; çalışma alanları KDE gibi bütün ekranlarda ortak, her ekranın kendi layout'u var, ekran ayarları `[outputs."AD"]`, kesirli ölçek protokolü; kullanıcı kararı: ekran başına ayrı çalışma alanları ileride seçenek olarak gelecek, Aşama 4'te Plasma'nın Pager'ı buna göre değiştirilebilir); 3.3 Intel + NVIDIA (HDMI-A-2) ve uyku sonrası dönüş (harici ekran bulununca; NVIDIA kartını boşuna açmak pili tüketebilir); 3.4 touchpad jestleri (2026-12-04 tamamlandı ve onaylandı; 3 parmak scrolling görünümü, 4 parmak çalışma alanı, parmağı takip edip hızla oturuyor); 3.5 xwayland-satellite ile X11 uygulamaları (2026-12-04 tamamlandı ve onaylandı; niri gibi isteğe bağlı başlatma: kwm X11 soketlerini açıp DISPLAY veriyor, ilk X11 programı bağlanınca satellite başlıyor; satellite Nix paketine gömülü). kwm, grafik oturumun içinde başlatılınca pencere olarak, TTY'den başlatılınca ekranda açılıyor (`--backend` ile seçilebilir).

- udev/DRM backend, libseat ile oturum, libinput (touchpad jestleri dahil).
- Birden fazla ekran: ekran ekleyip çıkarma, ölçekleme (kesirli ölçek dahil), yenileme hızı.
- Multi-GPU: iGPU'da render, NVIDIA çıkışına kopyalama.
- Konsol (TTY) geçişi, çökme durumunda güvenli çıkış.
- xwayland-satellite ile X11 uygulamaları (Steam dahil).

**Kabul:** TTY'den başlatılan kwm'de dahili ekran ve HDMI'ye bağlı harici ekran çalışıyor, touchpad jestleri çalışıyor, Steam açılıyor.

### Aşama 4: Plasma shell (ilk günlük kullanım hedefi)

Parçalar: 4.1 panel ve masaüstü: layer-shell, kde_output_order_v1, kde_primary_output_v1, org_kde_plasma_shell rolleri ve konumları (applet popup, bildirim, OSD düzene girmeden Plasma'nın istediği yerde); Plasma'nın konum verdiği pencereler (panel ayarları) de düzene girmiyor; kenardaki paneller alan ayırmasa da pencereler altına girmiyor (avoid_panels), kde_screen_edge_v1 (şimdilik boş), xdg-activation; protokol tanımları plasma-wayland-protocols 1.23.0'dan kopyalandı (2026-12-04 tamamlandı ve onaylandı); 4.2 görev çubuğu (2026-12-04 tamamlandı ve onaylandı; pencere önizlemeleri Aşama 5'teki ekran paylaşımıyla: org_kde_plasma_window_management 21; pencereler başlık, uygulama, pid, etkinlik ve konumla duyuruluyor, görev çubuğundan etkinleştirme ve kapatma; küçültme yok); 4.3 sanal masaüstleri ve Pager (2026-12-04 tamamlandı ve onaylandı: org_kde_plasma_virtual_desktop_management 4, kararlı masaüstü kimlikleri, Pager'dan geçiş, ekleme ve silme, görev çubuğunda pencerenin masaüstü ve başka masaüstüne taşıma; output_entered "bu ekranda şu an gösterilen" anlamında, yalnızca etkin masaüstü için; adlandırma ve KWin DBus'u sonra); 4.4 global kısayollar (2026-12-05 tamamlandı ve onaylandı; iç içe denemede dıştaki KWin'in kısayolları zwp_keyboard_shortcuts_inhibit ile susturuluyor: org.kde.kglobalaccel Rust'ta, kglobalacceld 6.8 davranışı (bileşenler, setShortcutKeys bayrakları, yalnızca-Meta durum makinesi, normalizeKey), kglobalshortcutsrc okunuyor (yazma henüz yok), .desktop kısayolları programı başlatıyor; Qt tuş tabloları scripts/gen-qt-keys.pl ile qtbase'ten üretiliyor; org.kde.KWin.activeOutputName; servisler ancak boşsa alınıyor); 4.5 "Plasma (kwm)" oturumu (2026-12-05 yazıldı: startplasma-kwm, plasma-kwin_wayland.service yerine yalnızca o oturum için geçici systemd drop-in ile kwm --plasma-session; WAYLAND_DISPLAY ve DISPLAY DBus ve systemd ortamına, sonra org.kde.KWinWrapper; org.kde.KWin.Session closeWaylandWindows KWin gibi 10 saniye sonra bildirim, 2 dakika sonra yine de çıkış; SIGTERM ile düzgün kapanış; flake'te nixosModules.default ve programs.kwm.enable); 4.6 otomatik gizlenen ve pencerelerden kaçan paneller (kde_screen_edge_v1, set_panel_behavior). Ekran kilidi (KWin'in içinde) Aşama 5'te.

- SDDM'de "Plasma (kwm)" oturumu.
- İlk hedef: `scripts/plasmashell-nested.sh` ile iç içe kwm'de plasmashell'in panel ve masaüstünü çizmesi (layer-shell + `kde_output_order_v1` + `org_kde_plasma_shell`).
- Bölüm 3.3'teki Aşama 4 satırları: panel, masaüstü, bildirimler, görev çubuğu, Pager ve sanal masaüstleri, global kısayollar, dekorasyonlar.
- KDE sanal masaüstleri ile workspace'lerin tam eşleşmesi: masaüstü ekleme, silme ve yeniden adlandırma iki yönde de çalışıyor.

**Kabul:** "Plasma (kwm)" oturumuyla giriş yapılıyor; panel, görev çubuğu, bildirimler, KRunner ve Plasma'nın kendi kısayolları çalışıyor. Bir gün boyunca bu oturumla normal işler yapılabiliyor.

### Aşama 5: Ayarlar ve masaüstü servisleri

- Ekran, girdi ve gece ışığı ayarları Sistem Ayarları'ndan çalışıyor.
- Spectacle ile ekran görüntüsü, portal üzerinden ekran paylaşımı (tarayıcı, Discord, OBS).
- kwm'in kendi KCM sayfası: layout'lar, kısayollar, kurallar ve animasyon ayarları.

**Kabul:** Sistem Ayarları'nda ekran, fare ve touchpad değişiklikleri anında uygulanıyor; Discord'da ekran paylaşımı çalışıyor.

### Aşama 6: Oturum güvenliği ve görsellik

- Ekran kilidi, idle, DPMS ve uyku öncesi kilitleme.
- Blur, kontrast, gölge ve slide protokolleri (Plasma panelleri ve menüleri bulanık).
- Odak kenarı, köşe yuvarlama ve pencere gölgeleri.
- Kullanıcının kendi animasyon shader'ları (niri'deki gibi): pencere açılma, kapanma ve boyut değişimi için config'ten GLSL kodu; shader hataları kwm'i çökertmeden ekranda gösterilir (kullanıcı kararı, 2026-12-04).

**Kabul:** kapak kapatılıp açılınca ekran kilitli geliyor, kilit ekranı aşılamıyor; paneller Plasma'daki gibi görünüyor.

### Aşama 7: Dahili Xwayland ve ileri özellikler

- xwayland-satellite yerine Smithay X11Wm ile dahili Xwayland: X11 pencerelerinin konum istekleri, XEmbed sistem tepsisi, oyunlarda daha iyi uyum.
- Genel Bakış ve masaüstü ızgarası.
- VRR, doğrudan tarama (direct scanout) ve oyun performansı.
- Oturum geri yükleme.

**Kabul:** Steam oyunları (Proton dahil) ve X11 uygulamaları KWin oturumundaki kadar sorunsuz.

### Aşama 8: Yayın

- nixpkgs'e paket ve NixOS modülü önerisi, belgeler, kalıcı proje adı.

## 6. Riskler

| Risk | Etki | Önlem |
|---|---|---|
| KWin'in DBus arayüzleri belgelenmemiş ve her Plasma sürümünde değişebiliyor. | Plasma güncellemesi bir özelliği kırabilir. | Plasma sürümü nixpkgs ile sabitleniyor. Her Plasma güncellemesinde Aşama 4-5 testleri yeniden çalıştırılıyor. |
| plasmashell bazı yerlerde KWin'in varlığını varsayıyor olabilir. | Bazı Plasma özellikleri hiç çalışmayabilir. | Aşama 0'daki araştırma bunu erkenden ortaya çıkaracak. Çalışmayan özellikler belgeye yazılıyor. |
| Intel ve NVIDIA ikilisinde multi-GPU. | Harici ekran çalışmayabilir ya da yavaş olabilir. | Aşama 3'te öncelikli iş. Smithay ve niri'nin bu konudaki çözümleri referans alınıyor. |
| Plasma 6.8 ve sonrasında KDE'nin Wayland tarafındaki değişiklikleri. | Protokoller yeni sürümlere geçebilir. | `plasma-wayland-protocols` sürümleri takip ediliyor. |
| Kapsam çok büyük. | Proje hiç kullanılabilir hale gelmeyebilir. | Aşama 4 sonunda günlük kullanıma geçilebilecek bir sürüm hedefleniyor; geri kalan her şey bunun üzerine ekleniyor. |

## 7. Çalışma düzeni

- Her aşama küçük, tek başına test edilebilir işlere bölünüyor. Her işin sonunda test ve gerekirse ekran görüntüsü var.
- Kullanıcının rolü: karar vermek, aşama sonunda denemek ve onaylamak. Plan ve işler kullanıcının kod bilgisine göre değil, projenin gerçek zorluğuna göre sunuluyor.
- Kararlar, ilerleme ve öğrenilenler Kioku'daki proje sayfasına (`projects/kwm`) yazılıyor.
