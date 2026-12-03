# Global kısayollar (kglobalaccel)

Tarih: 2026-12-03. kglobalacceld `v6.8.3`, kwin `v6.8.3`.

## Bulgu

- Plasma 6.8'de kglobalacceld bağımsız bir program değil, yalnızca bir kütüphane (`KGlobalAccelD`, `add_library`). Ayrı bir `kglobalacceld` ikilisi derlenmiyor ve sistemde de yok.
- KWin bu kütüphaneyi kendi içinde çalıştırıyor (`src/globalshortcuts.cpp`: `std::make_unique<KGlobalAccelD>()`). Her tuş olayını `KGlobalAccelD::keyEvent(keyQt, state)` ile kütüphaneye veriyor. Fare tuşları için `pointerPressed`, tekerlek için `axisTriggered` kullanılıyor.
- DBus tarafında kütüphane `org.kde.KGlobalAccel` ve her bileşen için `org.kde.kglobalaccel.Component` nesnelerini sunuyor. Uygulamalar (KF6 GlobalAccel istemcisi) kısayollarını buraya kaydediyor. Kısayollar `kglobalshortcutsrc` dosyasında tutuluyor.

## Seçenekler

1. **Rust'ta yeniden yazmak (önerilen).** kwm, `org.kde.KGlobalAccel` ve `org.kde.kglobalaccel.Component` arayüzlerini `zbus` ile kendisi sunar ve `kglobalshortcutsrc`'yi okuyup yazar. İstemci tarafı KDE Frameworks'ün bir parçası, yani KF6 boyunca kararlı. Tuş eşleme compositor'ın içinde yapılır; tuşun tüketilip tüketilmeyeceğine gecikmesiz karar verilir.
2. **C++ yardımcı süreç.** `KGlobalAccelD`'yi bağlayan küçük bir C++ programı. kwm her tuş olayını ona bir soket üzerinden gönderir. KDE'nin davranışı birebir gelir, ama her tuş basışında süreçler arası gidip gelme olur. Ayrıca projeye C++ ve Qt bağımlılığı girer.

## Karar

Seçenek 1. Uygulanacak davranış (yalnızca Meta'ya basmak, bağlamlar, izin listesi, çakışma kontrolü) `kglobalacceld/src` kaynağından birebir alınacak. Uyumluluk, Plasma'nın Kısayollar KCM'si ve KRunner kısayoluyla test edilecek (Aşama 4).
