# Araştırma (Aşama 0)

| Belge | Soru | Sonuç |
|---|---|---|
| [01-plasmashell-protokolleri.md](01-plasmashell-protokolleri.md) | plasmashell KWin olmadan ne ister? | layer-shell + `kde_output_order_v1` olmadan hiçbir yüzey çizmiyor; protokol bağları nixpkgs XML'lerinden üretilecek |
| [02-kwin-dbus.md](02-kwin-dbus.md) | Plasma bileşenleri KWin'den hangi DBus arayüzlerini ister? | Aşamalara dağıtılmış liste |
| [03-kglobalaccel.md](03-kglobalaccel.md) | Global kısayollar KWin olmadan nasıl çalışır? | kglobalacceld yalnızca kütüphane; arayüz Rust'ta yeniden yazılacak |
| [04-ekran-kilidi.md](04-ekran-kilidi.md) | Ekran kilidi nasıl bağlanır? | KScreenLocker kütüphanesini saran C++ yardımcı; yedek `ext-session-lock-v1` |
| [05-multi-gpu.md](05-multi-gpu.md) | Intel + NVIDIA nasıl çalışır? | Smithay `MultiRenderer`; render Intel'de, ikincil ekranda varsayılan 8-bit |
| [06-oturum.md](06-oturum.md) | Plasma oturumu compositor'ı nasıl başlatır? | `plasma-kwin_wayland.service` drop-in'i ve `org.kde.KWinWrapper` adı |
