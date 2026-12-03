# KWin'in DBus arayüzleri ve kullananlar

Tarih: 2026-12-03. Kaynaklar `v6.8.3`: kwin, plasma-workspace, powerdevil, kscreen, xdg-desktop-portal-kde, spectacle. plasma-desktop (girdi KCM'leri) ve kdeplasma-addons taranmadı.

## KWin'in sunduğu arayüzler

`org.kde.KWin` adı altında: `org.kde.KWin` (`/KWin`), `org.kde.KWin.Session` (`/Session`), `org.kde.KWin.VirtualDesktopManager`, `org.kde.KWin.NightLight`, `org.kde.KWin.ScreenShot2`, `org.kde.KWin.InputDevice`, `org.kde.KWin.InputDeviceManager`, `org.kde.KWin.TabletModeManager`, `org.kde.KWin.Plugins`, `org.kde.KWin.EIS.RemoteDesktop`, `org.kde.KWin.EIS.InputCapture`, `org.kde.KWin.DwellClicker`, `org.kde.KWin.WindowsRunner` (KRunner), `org.kde.KeyboardLayouts`, `org.kde.kwin.Compositing`, `org.kde.kwin.Effects`, `org.kde.kwin.Scripting`, `org.kde.kwin.ColorPicker`, `org.kde.kwin.VirtualKeyboard`, `org.kde.touchpad`.

Ayrıca `kglobalaccel` (bkz. [03-kglobalaccel.md](03-kglobalaccel.md)) ve ekran kilidinin `org.freedesktop.ScreenSaver` arayüzü (bkz. [04-ekran-kilidi.md](04-ekran-kilidi.md)) KWin sürecinin içinde çalışıyor.

## Kimin neyi kullandığı

| Arayüz | Kullanan | Aşama |
|---|---|---|
| `org.kde.KWinWrapper` (DBus adı) | `startplasma` bu adı bekliyor; `plasma-kwin_wayland.service` `BusName=` ile bağlı | 4 |
| `org.kde.KWin.Session` | ksmserver: oturum kaydetme ve çıkış | 4 |
| `org.kde.KWin.VirtualDesktopManager` | plasma-workspace (Pager, sanal masaüstü KCM'si) | 4 |
| `org.kde.KeyboardLayouts` | klavye düzeni widget'ı, kilit ekranı alt bilgisi | 4 |
| `org.kde.KWin` `/KWin` (`reloadConfig` vb.) | plasma-workspace, kscreen, spectacle | 4 |
| `org.kde.KWin.WindowsRunner` | KRunner'ın pencere arama eklentisi | 5 |
| `org.kde.KWin.NightLight` | powerdevil, plasma-workspace (applet), kscreen | 5 |
| `org.kde.KWin.ScreenShot2` | spectacle, xdg-desktop-portal-kde | 5 |
| `org.kde.KWin.InputDevice(Manager)`, `org.kde.touchpad` | plasma-desktop girdi KCM'leri (taranmadı) | 5 |
| `org.kde.KWin.BlendChanges` | plasma-workspace (tema değişiminde geçiş efekti) | 6 |
| `org.kde.KWin.Effect.OutputLocator1` | kscreen (ekranı tanımla) | 6 |
| `org.kde.KWin.Effect.WindowView1`, `HighlightWindow` | plasma-workspace (görev çubuğu efektleri) | 7 |
| `org.kde.KWin.EIS.*`, `org.kde.kwin.ColorPicker` | xdg-desktop-portal-kde (uzak masaüstü, girdi yakalama, renk seçici) | 7 |

## Not

Bu arayüzler belgelenmemiş ve sürümden sürüme değişebiliyor. Uygulama yazarken KWin'in `src/**/org.kde.*.xml` tanımları ve `Q_CLASSINFO("D-Bus Interface", …)` sınıfları referans alınacak. Rust tarafında `zbus` kullanılacak.
