# Plasma oturumunun compositor'ı başlatması

Tarih: 2026-12-03. plasma-workspace ve kwin `v6.8.3`.

## Bulgu

- `plasma-workspace-wayland.target`, `plasma-kwin_wayland.service`'i hem `Requires=` hem `BindsTo=` ile bağlıyor. Compositor kapanırsa oturum da kapanıyor.
- `plasma-kwin_wayland.service`:
  ```ini
  [Service]
  ExecStart=…/kwin_wayland_wrapper --xwayland
  BusName=org.kde.KWinWrapper
  ```
  `startplasma` de `org.kde.KWinWrapper` adının DBus'ta belirmesini bekliyor.
- `kwin_wayland_wrapper`, Wayland soketini açıp `WAYLAND_DISPLAY`'i systemd ve DBus ortamına aktarıyor; KWin çökerse soketi koruyup yeniden başlatıyor.

## kwm için plan

- SDDM'de ayrı bir "Plasma (kwm)" girişi olacak. Bu giriş, ortam değişkeniyle (`KWM_SESSION=1`) normal `startplasma-wayland`'i çağıracak.
- `plasma-kwin_wayland.service` için bir systemd drop-in, bu değişken varken `ExecStart`'ı `kwm --session` yapacak. Normal Plasma oturumu hiç değişmeyecek.
- kwm, oturum modunda `org.kde.KWinWrapper` adını alacak, Wayland soketini açacak ve `WAYLAND_DISPLAY`'i `systemctl --user import-environment` ve DBus ortamına aktaracak.
- Wrapper'ın "çökünce yeniden başlat" özelliği ilk sürümde olmayacak; kwm çökerse oturum kapanır ve SDDM'e dönülür.

Bu yaklaşım Aşama 4'te uygulanacak ve normal Plasma oturumunu bozmadığı doğrulanacak.
