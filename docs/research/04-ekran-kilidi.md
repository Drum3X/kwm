# Ekran kilidi (kscreenlocker)

Tarih: 2026-12-03. kscreenlocker `v6.8.3`, kwin `v6.8.3`.

## Bulgu

- kscreenlocker iki parçadan oluşuyor:
  - `KScreenLocker` kütüphanesi (`KSldApp`). `org.freedesktop.ScreenSaver` DBus arayüzünü, logind ile bağlantıyı ve kilit durumunu yönetiyor.
  - `kscreenlocker_greet` programı. Kilit ekranını çizen ve şifreyi soran ayrı bir süreç.
- KWin kütüphaneyi kendi içinde çalıştırıyor (`src/wayland_server.cpp`: `initScreenLocker`). Greeter başlamadan önce KWin ona özel bir Wayland bağlantısı açıyor (`createScreenLockerConnection`) ve bu bağlantının dosya tanıtıcısını `KSldApp::setWaylandFd` ile veriyor.
- KWin bu bağlantıyı "kilit istemcisi" olarak tanıyor. Kilitliyken yalnızca bu istemcinin yüzeylerini gösteriyor ve girdiyi yalnızca ona veriyor.
- Greeter `ext-session-lock-v1` kullanmıyor; kaynakta bu protokole hiç atıf yok.

## Seçenekler

1. **C++ yardımcı süreç (önerilen).** `KScreenLocker`'ı bağlayan küçük bir program (`kwm-locker`). Özel bir kwm protokolüyle compositor'dan ayrıcalıklı bir Wayland bağlantısı ister ve kütüphaneye verir. kwm bu bağlantının istemcisini KWin gibi kilit istemcisi olarak işaretler. Plasma'nın kilit ekranı, ayarları ve PowerDevil entegrasyonu olduğu gibi çalışır.
2. **`ext-session-lock-v1` ve başka bir kilitleyici.** kwm `org.freedesktop.ScreenSaver`'ı kendisi sunar, kilitleme için swaylock gibi bir program çalıştırır. Plasma'nın kilit ekranı görünümü ve ayarları kaybolur.

## Karar

Aşama 6'da Seçenek 1 denenecek. `ext-session-lock-v1` desteği Smithay'de hazır olduğu için yine eklenecek. Seçenek 1 sorun çıkarırsa yedek olarak kalacak.

Güvenlik kuralı: kilit istemcisi çökerse ekran açılmamalı. KWin bu durumda kırmızı bir "kilit ekranı çöktü" penceresi gösteriyor; kwm de aynı şekilde kilitli kalmalı.
