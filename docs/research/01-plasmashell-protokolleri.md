# plasmashell ve Plasma'nın Wayland protokolleri

Tarih: 2026-12-03. Plasma 6.8.3 (nixpkgs), plasma-workspace `v6.8.3` kaynağı.

## Yöntem

1. plasma-workspace kaynağında hangi protokol XML'lerinden istemci kodu üretildiği ve hangi KDE arayüzlerinin çağrıldığı tarandı.
2. plasmashell, layer-shell destekleyen ama KDE protokolü sunmayan bir compositor'da (niri 26.04, iç içe winit) `WAYLAND_DEBUG=1` ile çalıştırıldı. Deneme ayrı bir DBus oturumunda ve geçici `XDG_*` klasörlerinde yapıldı; gerçek ayarlara dokunulmadı. Betik: `scratchpad/plasmatest/run.sh` (geçici).

## Kaynak koddan çıkan liste

| Bileşen | Protokoller |
|---|---|
| `shell/` (plasmashell) | `plasma-shell`, `kde-screen-edge-v1`, `kde-primary-output-v1`, `kde-output-order-v1`; paneller ve masaüstü için LayerShellQt (`zwlr_layer_shell_v1`) |
| `libtaskmanager` (görev çubuğu) | `plasma-window-management`, `org-kde-plasma-virtual-desktop`, `zkde-screencast-unstable-v1` (pencere önizlemeleri) |
| `libkworkspace` | `kde-output-order-v1` |
| `devicenotifications` | `kde-output-device-v2` |
| OSD pencereleri | `org_kde_plasma_surface` rolü (`role_onscreendisplay`) |

Önemli değişiklik: Plasma 6.8'de paneller ve masaüstü LayerShellQt ile `zwlr_layer_shell_v1` kullanıyor. `org_kde_plasma_shell` artık yalnızca ek roller (OSD, bildirim, panel davranışı) için gerekli. Bu, işi kolaylaştırıyor çünkü Smithay layer-shell'i hazır sunuyor.

## Canlı deneme sonucu

- niri'nin sunduğu global'lerde KDE'ye özel olarak yalnızca `org_kde_kwin_server_decoration_manager` vardı.
- **Boş ayarlarla:** plasmashell varsayılan paneli oluşturan betikte çöktü (SIGSEGV, `WorkspaceScripting::Panel::setHeight` içinde boş `KConfigGroup`).
- **Gerçek ayarların kopyasıyla:** çökmedi ama 28 saniye boyunca hiçbir yüzey (panel, masaüstü) oluşturmadı. layer-shell'i hiç bağlamadı.

**Kök neden:** `libkworkspace/outputorderwatcher.cpp`, ekran listesini yalnızca `kde_output_order_v1`'den alıyor. Protokol yoksa liste boş kalıyor ve plasmashell hiç ekran görmüyor. Panel ve masaüstü oluşturulmuyor. Boş ayarlarla görülen çökme de aynı sebepten: varsayılan panel ekransız oluşturulmaya çalışılıyor.

## Sonuç

plasmashell'in ekrana gelmesi için gereken en küçük set (Aşama 4'ün ilk adımı):

1. `zwlr_layer_shell_v1` (Smithay'de hazır)
2. `kde_output_order_v1` (zorunlu; bu olmadan hiçbir şey çizilmiyor)
3. `org_kde_plasma_shell` (OSD, bildirim ve panel rolleri)
4. `kde_screen_edge_v1` (otomatik gizlenen paneller)
5. `xdg_activation_v1`, `xdg-decoration` ve `org_kde_kwin_server_decoration` (bunların çoğu Smithay'de hazır)

Görev çubuğu için ayrıca `org_kde_plasma_window_management` ve `org_kde_plasma_virtual_desktop_management` gerekiyor.

## Protokol bağları (Rust)

`wayland-protocols-plasma` crate'i (0.3.12) eski bir protokol kopyası içeriyor:

| Protokol | Crate sürümü | Plasma 6.8 sürümü |
|---|---|---|
| `plasma-window-management` | 18 | 23 |
| `kde-output-device-v2` | 11 | 26 |
| `kde-output-management-v2` | 12 | 22 |
| `org-kde-plasma-virtual-desktop` | 2 | 4 |
| `zkde-screencast-unstable-v1` | 4 | 6 |
| `plasma-shell` | 8 | 8 |

**Karar:** `kwm-kde`, bağları `wayland-scanner` ile doğrudan nixpkgs'teki `plasma-wayland-protocols` paketinin XML'lerinden üretecek. Böylece protokol sürümleri sistemdeki Plasma ile her zaman aynı olacak.
